use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

use byteorder::{BigEndian, ReadBytesExt};
use eyre::{OptionExt, WrapErr, eyre};
use tracing::instrument;

use crate::{
    danmaku_xml_to_ass::{DamakuXmlDTag, DanmakuXmlITag},
    protobuf::DmSegMobileReply,
};

pub fn filename_filter(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\\' | '/' | '\n' => ' ',
            ':' => '：',
            '*' => '⭐',
            '?' => '？',
            '"' => '\'',
            '<' => '《',
            '>' => '》',
            '|' => '丨',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .trim_end_matches('.')
        .trim()
        .to_string()
}

enum BoxSizeField {
    SizeExtendToEnd,
    LargeSize,
    NormalSize(u32),
}

impl From<u32> for BoxSizeField {
    fn from(size: u32) -> Self {
        match size {
            0 => BoxSizeField::SizeExtendToEnd,
            1 => BoxSizeField::LargeSize,
            _ => BoxSizeField::NormalSize(size),
        }
    }
}

#[instrument(level = "error", skip_all, fields(file_path = ?file_path))]
pub fn is_mp4_complete(file_path: &Path) -> eyre::Result<bool> {
    let file = File::open(file_path).wrap_err(format!("打开文件`{}`失败", file_path.display()))?;
    let real_size = file
        .metadata()
        .wrap_err(format!("获取文件`{}`元数据失败", file_path.display()))?
        .len();
    let mut reader = BufReader::new(file);
    let mut total_size: u64 = 0;

    let mut has_moov_box = false;
    let mut is_first_box = true;

    loop {
        // 读取Box尺寸字段
        let box_size_field: BoxSizeField = match reader.read_u32::<BigEndian>() {
            Ok(s) => s.into(),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, // 正常结束
            Err(e) => return Err(eyre!(e)),
        };
        // 读取Box类型字段
        let mut box_type_bytes = [0u8; 4];
        if let Err(e) = reader.read_exact(&mut box_type_bytes) {
            // 如果在读取type时就结束了，说明文件在box header中间被截断
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                return Ok(false);
            }
            return Err(eyre!(e));
        }
        // 如果是第一个Box，检查是否是 'ftyp' Box
        if is_first_box {
            if &box_type_bytes != b"ftyp" {
                // 如果第一个box不是 'ftyp'，则认为它不是一个标准的MP4文件
                return Ok(false);
            }
            is_first_box = false;
        }
        // 检查是否有 'moov' Box
        if &box_type_bytes == b"moov" {
            has_moov_box = true;
        }

        // 获取Box尺寸
        let box_size = match box_size_field {
            // Box延伸到文件末尾，直接返回true
            BoxSizeField::SizeExtendToEnd => return Ok(true),
            BoxSizeField::LargeSize => {
                // 对于尺寸非常大的Box(大于4GB)，其真实的尺寸是一个64位的整数，紧跟在类型字段后面
                let large_box_size = reader.read_u64::<BigEndian>()?;
                // 头部总共16字节(box_size 4 + box_type 4 + large_box_size 8)
                if large_box_size < 16 {
                    // 如果连16字节都不够，说明有问题
                    return Ok(false);
                }
                // 跳过Box剩余的部分
                #[allow(clippy::cast_possible_wrap)]
                reader.seek_relative((large_box_size - 16) as i64)?;
                large_box_size
            }
            BoxSizeField::NormalSize(box_size) => {
                // 头部总共8字节 (size 4 + type 4)
                if box_size < 8 {
                    // 如果连8字节都不够，说明有问题
                    return Ok(false);
                }
                // 跳过Box剩余的部分
                reader.seek_relative(i64::from(box_size - 8))?;

                u64::from(box_size)
            }
        };

        total_size += box_size;

        if total_size > real_size {
            // 如果总大小超过了实际文件大小，说明有问题
            return Ok(false);
        }
    }

    Ok(real_size == total_size && has_moov_box)
}

#[instrument(level = "error", skip_all, fields(file_path = ?file_path, expected_size = expected_size))]
pub fn is_flac_complete(file_path: &Path, expected_size: u64) -> eyre::Result<bool> {
    let mut file =
        File::open(file_path).wrap_err(format!("打开文件`{}`失败", file_path.display()))?;
    let real_size = file
        .metadata()
        .wrap_err(format!("获取文件`{}`元数据失败", file_path.display()))?
        .len();
    // fLaC magic (4) + metadata block header (4) + STREAMINFO payload (34)
    const MIN_FLAC_HEADER_SIZE: u64 = 42;
    if real_size < MIN_FLAC_HEADER_SIZE {
        return Ok(false);
    }
    if expected_size > 0 && real_size != expected_size {
        return Ok(false);
    }
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)
        .wrap_err(format!("读取FLAC文件魔数失败: `{}`", file_path.display()))?;
    if &magic != b"fLaC" {
        return Ok(false);
    }

    let mut block_header = [0u8; 4];
    file.read_exact(&mut block_header).wrap_err(format!(
        "读取FLAC STREAMINFO块头失败: `{}`",
        file_path.display()
    ))?;
    let block_type = block_header[0] & 0x7F;
    let block_len = u32::from_be_bytes([0, block_header[1], block_header[2], block_header[3]]);
    // First metadata block must be STREAMINFO (type 0) with the fixed 34-byte payload.
    Ok(block_type == 0 && block_len == 34)
}

pub trait ToXml {
    fn to_xml(&self, cid: i64) -> eyre::Result<String>;
}

impl ToXml for Vec<DmSegMobileReply> {
    #[instrument(level = "error", skip_all, fields(cid = cid))]
    fn to_xml(&self, cid: i64) -> eyre::Result<String> {
        let elems = self
            .iter()
            .flat_map(|reply| &reply.elems)
            .map(|elem| DamakuXmlDTag {
                p: format!(
                    "{},{},{},{},{},{},{},{}",
                    elem.progress / 1000,
                    elem.mode,
                    elem.fontsize,
                    elem.color,
                    elem.ctime,
                    elem.pool,
                    elem.mid_hash.clone(),
                    elem.id_str.clone(),
                ),
                body: Some(elem.content.clone()),
            })
            .collect();

        let i_tag = DanmakuXmlITag { chatid: cid, elems };

        let xml = yaserde::ser::to_string(&i_tag).map_err(|e| eyre!(e))?;

        Ok(xml)
    }
}

#[allow(clippy::cast_possible_truncation)]
#[allow(clippy::cast_sign_loss)]
#[allow(clippy::similar_names)]
pub fn seconds_to_srt_time(seconds: f64) -> String {
    let total_ms = (seconds * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

#[instrument(level = "error", skip_all)]
pub fn get_ffmpeg_program() -> eyre::Result<PathBuf> {
    let ffmpeg_program = std::env::current_exe()
        .wrap_err("获取当前可执行文件路径失败")?
        .parent()
        .ok_or_eyre("获取当前可执行文件所在目录失败")?
        .join("com.lanyeeee.bilibili-video-downloader-ffmpeg");

    Ok(ffmpeg_program)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_valid_flac_bytes() -> Vec<u8> {
        let mut bytes = b"fLaC".to_vec();
        // last-metadata-block flag set, STREAMINFO type 0, length 34
        bytes.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
        bytes.extend_from_slice(&[0u8; 34]);
        bytes
    }

    #[test]
    fn is_flac_complete_validates_magic_streaminfo_and_expected_size() {
        let dir = std::env::temp_dir().join(format!("bvd-flac-check-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let valid_flac = dir.join("valid.flac");
        std::fs::write(&valid_flac, minimal_valid_flac_bytes()).unwrap();
        let len = std::fs::metadata(&valid_flac).unwrap().len();
        assert!(is_flac_complete(&valid_flac, len).unwrap());
        assert!(!is_flac_complete(&valid_flac, len + 10).unwrap());
        assert!(!is_mp4_complete(&valid_flac).unwrap());

        let truncated = dir.join("truncated.flac");
        // STREAMINFO header claims 34 bytes, but the payload is incomplete.
        std::fs::write(&truncated, b"fLaC\x00\x00\x00\x22payload").unwrap();
        let truncated_len = std::fs::metadata(&truncated).unwrap().len();
        assert!(!is_flac_complete(&truncated, truncated_len).unwrap());

        let bad_magic = dir.join("bad.flac");
        let mut bad_magic_bytes = minimal_valid_flac_bytes();
        bad_magic_bytes[0..4].copy_from_slice(b"fTyp");
        std::fs::write(&bad_magic, &bad_magic_bytes).unwrap();
        let bad_len = std::fs::metadata(&bad_magic).unwrap().len();
        assert!(!is_flac_complete(&bad_magic, bad_len).unwrap());

        let bad_block_type = dir.join("bad-type.flac");
        let mut bad_type_bytes = minimal_valid_flac_bytes();
        bad_type_bytes[4] = 0x81; // last block, type 1 (PADDING), not STREAMINFO
        std::fs::write(&bad_block_type, &bad_type_bytes).unwrap();
        let bad_type_len = std::fs::metadata(&bad_block_type).unwrap().len();
        assert!(!is_flac_complete(&bad_block_type, bad_type_len).unwrap());

        let bad_block_len = dir.join("bad-len.flac");
        let mut bad_len_bytes = minimal_valid_flac_bytes();
        bad_len_bytes[7] = 0x21; // STREAMINFO length 33 instead of 34
        std::fs::write(&bad_block_len, &bad_len_bytes).unwrap();
        let bad_block_len_size = std::fs::metadata(&bad_block_len).unwrap().len();
        assert!(!is_flac_complete(&bad_block_len, bad_block_len_size).unwrap());

        let too_short = dir.join("short.flac");
        std::fs::write(&too_short, b"fLa").unwrap();
        assert!(!is_flac_complete(&too_short, 3).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
