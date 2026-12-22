use eyre::eyre;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    get_bangumi_info_params::GetBangumiInfoParams, get_cheese_info_params::GetCheeseInfoParams,
    get_fav_info_params::GetFavInfoParams, get_normal_info_params::GetNormalInfoParams,
    get_user_video_info_params::GetUserVideoInfoParams,
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SearchInputType {
    #[default]
    Auto,
    Normal,
    Bangumi,
    Cheese,
    UserVideo,
    Fav,
    AudioSingle,
    AudioMenu,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct GetAudioSingleInfoParams {
    pub sid: i64,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct GetAudioMenuInfoParams {
    pub am_id: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub enum SearchParams {
    Normal(GetNormalInfoParams),
    Bangumi(GetBangumiInfoParams),
    Cheese(GetCheeseInfoParams),
    UserVideo(GetUserVideoInfoParams),
    Fav(GetFavInfoParams),
    AudioSingle(GetAudioSingleInfoParams),
    AudioMenu(GetAudioMenuInfoParams),
    Auto(String),
}

pub fn extract_audio_sid(input: &str) -> Option<i64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Direct ID: au123 / AU123
    if let Some(rest) = strip_prefix_ascii_ci(trimmed, "au")
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return rest.parse::<i64>().ok().filter(|&id| id > 0);
    }

    // URL forms: https://www.bilibili.com/audio/au123, https://m.bilibili.com/audio/au123?..., bilibili://music/detail/123
    if let Some(id) = extract_path_id_after_marker(trimmed, "/audio/au") {
        return Some(id);
    }
    if let Some(id) = extract_path_id_after_marker(trimmed, "bilibili://music/detail/") {
        return Some(id);
    }

    None
}

pub fn extract_audio_am_id(input: &str) -> Option<i64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Direct ID: am123 / AM123
    if let Some(rest) = strip_prefix_ascii_ci(trimmed, "am")
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return rest.parse::<i64>().ok().filter(|&id| id > 0);
    }

    // URL forms: https://www.bilibili.com/audio/am123, https://m.bilibili.com/audio/am123?..., bilibili://music/menu/detail/123
    if let Some(id) = extract_path_id_after_marker(trimmed, "/audio/am") {
        return Some(id);
    }
    if let Some(id) = extract_path_id_after_marker(trimmed, "bilibili://music/menu/detail/") {
        return Some(id);
    }

    None
}

pub fn parse_search_input(input: &str, mode: SearchInputType) -> eyre::Result<SearchParams> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(eyre!("搜索内容不能为空"));
    }

    match mode {
        SearchInputType::AudioSingle => {
            if let Some(sid) = extract_audio_sid(trimmed).or_else(|| parse_positive_digits(trimmed))
            {
                return Ok(SearchParams::AudioSingle(GetAudioSingleInfoParams { sid }));
            }
            Err(eyre!(
                "解析音频单曲输入失败，请输入正确的链接或ID(如 au123 / bilibili.com/audio/au123)"
            ))
        }
        SearchInputType::AudioMenu => {
            if let Some(am_id) =
                extract_audio_am_id(trimmed).or_else(|| parse_positive_digits(trimmed))
            {
                return Ok(SearchParams::AudioMenu(GetAudioMenuInfoParams { am_id }));
            }
            Err(eyre!(
                "解析音频歌单输入失败，请输入正确的链接或ID(如 am123 / bilibili.com/audio/am123)"
            ))
        }
        SearchInputType::Normal => parse_normal_input(trimmed)
            .map(SearchParams::Normal)
            .ok_or_else(|| eyre!("解析普通视频输入失败，请输入正确的链接或ID(如 av... / BV...)")),
        SearchInputType::Bangumi => parse_bangumi_input(trimmed)
            .map(SearchParams::Bangumi)
            .ok_or_else(|| eyre!("解析番剧输入失败，请输入正确的链接或ID(如 ep... / ss...)")),
        SearchInputType::Cheese => parse_cheese_input(trimmed)
            .map(SearchParams::Cheese)
            .ok_or_else(|| eyre!("解析课程输入失败，请输入正确的链接或ID(如 ep... / ss...)")),
        SearchInputType::UserVideo => parse_uid_input(trimmed)
            .map(|mid| SearchParams::UserVideo(GetUserVideoInfoParams { mid, pn: 1 }))
            .ok_or_else(|| eyre!("解析UP主输入失败，请输入正确的个人空间链接或ID(如 uid...)")),
        SearchInputType::Fav => parse_fav_input(trimmed)
            .map(|media_list_id| SearchParams::Fav(GetFavInfoParams { media_list_id, pn: 1 }))
            .ok_or_else(|| eyre!("解析收藏夹输入失败，请输入正确的收藏夹链接或ID(如 fid...)")),
        SearchInputType::Auto => {
            if let Some(sid) = extract_audio_sid(trimmed) {
                return Ok(SearchParams::AudioSingle(GetAudioSingleInfoParams { sid }));
            }
            if let Some(am_id) = extract_audio_am_id(trimmed) {
                return Ok(SearchParams::AudioMenu(GetAudioMenuInfoParams { am_id }));
            }
            if let Some(normal) = parse_normal_input(trimmed) {
                return Ok(SearchParams::Normal(normal));
            }
            if let Some(bangumi) = parse_bangumi_input(trimmed) {
                return Ok(SearchParams::Bangumi(bangumi));
            }
            if let Some(fid) = parse_fav_input_strict(trimmed) {
                return Ok(SearchParams::Fav(GetFavInfoParams {
                    media_list_id: fid,
                    pn: 1,
                }));
            }
            if let Some(uid) = parse_uid_input_strict(trimmed) {
                return Ok(SearchParams::UserVideo(GetUserVideoInfoParams {
                    mid: uid,
                    pn: 1,
                }));
            }
            Err(eyre!(
                "解析输入失败，请输入正确的链接或ID(如 av... / BV... / ep... / ss... / au... / am... / uid... / fid...)"
            ))
        }
    }
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() {
        return None;
    }
    let (head, tail) = s.split_at(prefix.len());
    if head.eq_ignore_ascii_case(prefix) {
        Some(tail)
    } else {
        None
    }
}

fn parse_positive_digits(s: &str) -> Option<i64> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<i64>().ok().filter(|&id| id > 0)
    } else {
        None
    }
}

fn extract_path_id_after_marker(input: &str, marker: &str) -> Option<i64> {
    let lower = input.to_ascii_lowercase();
    let idx = lower.find(&marker.to_ascii_lowercase())?;
    let rest = &input[idx + marker.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    // Ensure the digits end at a URL boundary (end of string, `/`, `?`, `#`, `&`)
    let after = &rest[digits.len()..];
    if !after.is_empty() && !after.starts_with(['/', '?', '#', '&']) {
        return None;
    }
    digits.parse::<i64>().ok().filter(|&id| id > 0)
}

fn parse_normal_input(input: &str) -> Option<GetNormalInfoParams> {
    if let Some(rest) = strip_prefix_ascii_ci(input, "bv")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Some(GetNormalInfoParams::Bvid(format!("BV{rest}")));
    }
    if let Some(rest) = strip_prefix_ascii_ci(input, "av")
        && let Some(aid) = parse_positive_digits(rest)
    {
        return Some(GetNormalInfoParams::Aid(aid));
    }
    // URL with /video/BV... or /video/av...
    let lower = input.to_ascii_lowercase();
    if let Some(idx) = lower.find("/video/bv") {
        let rest = &input[idx + "/video/".len()..];
        let bvid: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if bvid.len() > 2 {
            return Some(GetNormalInfoParams::Bvid(bvid));
        }
    }
    if let Some(aid) = extract_path_id_after_marker(input, "/video/av") {
        return Some(GetNormalInfoParams::Aid(aid));
    }
    None
}

fn parse_bangumi_input(input: &str) -> Option<GetBangumiInfoParams> {
    if let Some(rest) = strip_prefix_ascii_ci(input, "ep")
        && let Some(ep_id) = parse_positive_digits(rest)
    {
        return Some(GetBangumiInfoParams::EpId(ep_id));
    }
    if let Some(rest) = strip_prefix_ascii_ci(input, "ss")
        && let Some(season_id) = parse_positive_digits(rest)
    {
        return Some(GetBangumiInfoParams::SeasonId(season_id));
    }
    if let Some(ep_id) = extract_path_id_after_marker(input, "/play/ep") {
        return Some(GetBangumiInfoParams::EpId(ep_id));
    }
    if let Some(season_id) = extract_path_id_after_marker(input, "/play/ss") {
        return Some(GetBangumiInfoParams::SeasonId(season_id));
    }
    None
}

fn parse_cheese_input(input: &str) -> Option<GetCheeseInfoParams> {
    match parse_bangumi_input(input)? {
        GetBangumiInfoParams::EpId(ep_id) => Some(GetCheeseInfoParams::EpId(ep_id)),
        GetBangumiInfoParams::SeasonId(season_id) => {
            Some(GetCheeseInfoParams::SeasonId(season_id))
        }
    }
}

fn parse_uid_input(input: &str) -> Option<i64> {
    parse_uid_input_strict(input).or_else(|| parse_positive_digits(input))
}

fn parse_uid_input_strict(input: &str) -> Option<i64> {
    if let Some(rest) = strip_prefix_ascii_ci(input, "uid")
        && let Some(uid) = parse_positive_digits(rest)
    {
        return Some(uid);
    }
    extract_path_id_after_marker(input, "space.bilibili.com/")
}

fn parse_fav_input(input: &str) -> Option<i64> {
    parse_fav_input_strict(input).or_else(|| parse_positive_digits(input))
}

fn parse_fav_input_strict(input: &str) -> Option<i64> {
    if let Some(rest) = strip_prefix_ascii_ci(input, "fid")
        && let Some(fid) = parse_positive_digits(rest)
    {
        return Some(fid);
    }
    extract_path_id_after_marker(input, "fid=")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_audio_single_ids_and_desktop_mobile_urls_in_auto_and_explicit_modes() {
        let cases = [
            "au123",
            "AU123",
            "  au123  ",
            "https://www.bilibili.com/audio/au123",
            "https://www.bilibili.com/audio/au123/",
            "https://www.bilibili.com/audio/au123?type=1&from=search",
            "http://bilibili.com/audio/au123#reply",
            "https://m.bilibili.com/audio/au123",
            "https://m.bilibili.com/audio/au123?type=1",
            "bilibili://music/detail/123?name=test",
        ];

        for input in cases {
            assert_eq!(
                parse_search_input(input, SearchInputType::Auto).unwrap(),
                SearchParams::AudioSingle(GetAudioSingleInfoParams { sid: 123 }),
                "Auto mode failed for: {input}"
            );
            assert_eq!(
                parse_search_input(input, SearchInputType::AudioSingle).unwrap(),
                SearchParams::AudioSingle(GetAudioSingleInfoParams { sid: 123 }),
                "AudioSingle mode failed for: {input}"
            );
            assert!(
                parse_search_input(input, SearchInputType::AudioMenu).is_err(),
                "AudioMenu mode should reject au input: {input}"
            );
        }

        // Bare digits accepted in explicit AudioSingle mode, rejected in Auto
        assert_eq!(
            parse_search_input("15664", SearchInputType::AudioSingle).unwrap(),
            SearchParams::AudioSingle(GetAudioSingleInfoParams { sid: 15664 })
        );
        assert!(parse_search_input("15664", SearchInputType::Auto).is_err());
    }

    #[test]
    fn parses_audio_menu_ids_and_desktop_mobile_urls_in_auto_and_explicit_modes() {
        let cases = [
            "am456",
            "AM456",
            "  am456  ",
            "https://www.bilibili.com/audio/am456",
            "https://www.bilibili.com/audio/am456/",
            "https://www.bilibili.com/audio/am456?type=6",
            "http://bilibili.com/audio/am456#top",
            "https://m.bilibili.com/audio/am456",
            "https://m.bilibili.com/audio/am456?type=6",
            "bilibili://music/menu/detail/456",
        ];

        for input in cases {
            assert_eq!(
                parse_search_input(input, SearchInputType::Auto).unwrap(),
                SearchParams::AudioMenu(GetAudioMenuInfoParams { am_id: 456 }),
                "Auto mode failed for: {input}"
            );
            assert_eq!(
                parse_search_input(input, SearchInputType::AudioMenu).unwrap(),
                SearchParams::AudioMenu(GetAudioMenuInfoParams { am_id: 456 }),
                "AudioMenu mode failed for: {input}"
            );
            assert!(
                parse_search_input(input, SearchInputType::AudioSingle).is_err(),
                "AudioSingle mode should reject am input: {input}"
            );
        }

        // Bare digits accepted in explicit AudioMenu mode
        assert_eq!(
            parse_search_input("10624", SearchInputType::AudioMenu).unwrap(),
            SearchParams::AudioMenu(GetAudioMenuInfoParams { am_id: 10624 })
        );
    }

    #[test]
    fn auto_mode_preserves_video_bangumi_fav_and_uid_parsing() {
        assert_eq!(
            parse_search_input("BV1Ps411Z7wy", SearchInputType::Auto).unwrap(),
            SearchParams::Normal(GetNormalInfoParams::Bvid("BV1Ps411Z7wy".to_string()))
        );
        assert_eq!(
            parse_search_input("av920756", SearchInputType::Auto).unwrap(),
            SearchParams::Normal(GetNormalInfoParams::Aid(920_756))
        );
        assert_eq!(
            parse_search_input("ep12345", SearchInputType::Auto).unwrap(),
            SearchParams::Bangumi(GetBangumiInfoParams::EpId(12345))
        );
        assert!(
            parse_search_input("https://www.bilibili.com/audio/au0", SearchInputType::Auto)
                .is_err()
        );
        assert!(parse_search_input("au123abc", SearchInputType::Auto).is_err());
    }
}
