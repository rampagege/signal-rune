//! GIF search as Signal Desktop does it: Giphy's API, reached through Signal's content proxy
//! (an HTTP CONNECT relay), so Giphy sees the search but not who asked, and Signal sees who
//! asked but not the search (the tunnel is TLS to Giphy). Same API key, rating and content
//! bundle as Signal Desktop (`ts/state/smart/fun/giphy.preload.ts`, AGPL-3.0).

use anyhow::Context as _;

use crate::model::Gif;

const API: &str = "https://api.giphy.com";
const API_KEY: &str = "ApVVlSyeBfNKK6UWtnBRq9CvAkWsxayB";
const PROXY: &str = "http://contentproxy.signal.org:443";
const RATING: &str = "pg-13";
const BUNDLE: &str = "messaging_non_clips";
const FIELDS: &str = "id,title,images.original.width,images.original.height,images.original.mp4,images.fixed_width.width,images.fixed_width.height,images.fixed_width.mp4,images.fixed_width_still.url";
/// Giphy takes at most 50 characters of query.
const MAX_QUERY: usize = 50;
pub const PAGE: u32 = 30;

/// The quick picks under the grid, as Signal's: (label, search; empty for trending).
pub const CATEGORIES: [(&str, &str, &str); 8] = [
    ("热门", "Trending", ""),
    ("庆祝", "Celebrate", "celebrate"),
    ("爱", "Love", "love"),
    ("赞", "Thumbs up", "thumbs-up"),
    ("惊讶", "Surprised", "surprised"),
    ("兴奋", "Excited", "excited"),
    ("难过", "Sad", "sad"),
    ("生气", "Angry", "angry"),
];

fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder().proxy(reqwest::Proxy::all(PROXY)?).timeout(std::time::Duration::from_secs(30)).build()?)
}

/// Random-length padding, as Signal adds, so the proxy can't tell searches apart by size.
fn padding() -> String {
    use rand::Rng as _;
    let mut rng = rand::rng();
    let n = rng.random_range(1..64);
    (0..n).map(|_| rng.random_range(b'a'..=b'z') as char).collect()
}

/// Only Giphy's CDN (what the proxy lets through, and all a result should point at).
fn is_cdn(url: &str) -> bool {
    ["https://media0.giphy.com/", "https://media1.giphy.com/", "https://media2.giphy.com/", "https://media3.giphy.com/", "https://media4.giphy.com/"].iter().any(|o| url.starts_with(o))
}

/// Trending (no query) or search results, from `offset`.
pub async fn search(query: Option<&str>, offset: u32) -> anyhow::Result<Vec<Gif>> {
    let mut url = url::Url::parse(API)?.join(if query.is_some() { "v1/gifs/search" } else { "v1/gifs/trending" })?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("api_key", API_KEY).append_pair("rating", RATING).append_pair("bundle", BUNDLE).append_pair("fields", FIELDS);
        if let Some(text) = query {
            q.append_pair("q", &text.chars().take(MAX_QUERY).collect::<String>());
        }
        q.append_pair("limit", &PAGE.to_string()).append_pair("offset", &offset.to_string());
    }
    let body = client()?.get(url).header("X-SignalPadding", padding()).send().await?.error_for_status()?.bytes().await?;
    let json: serde_json::Value = serde_json::from_slice(&body)?;
    // Giphy's "synthetic" answer (status 200, empty response id) means it failed.
    anyhow::ensure!(json["meta"]["response_id"].as_str().is_some_and(|r| !r.is_empty()), "{}", trf!("Giphy 暂时不可用", "Giphy is unavailable right now"));
    let num = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0) as u32;
    let gifs = json["data"]
        .as_array()
        .context(tr!("Giphy 返回格式不对", "Unexpected answer from Giphy"))?
        .iter()
        .filter_map(|g| {
            let images = &g["images"];
            let gif = Gif {
                id: g["id"].as_str()?.to_string(),
                title: g["title"].as_str().unwrap_or_default().to_string(),
                still: images["fixed_width_still"]["url"].as_str()?.to_string(),
                preview: images["fixed_width"]["mp4"].as_str()?.to_string(),
                preview_size: (num(&images["fixed_width"]["width"]), num(&images["fixed_width"]["height"])),
                mp4: images["original"]["mp4"].as_str()?.to_string(),
                size: (num(&images["original"]["width"]), num(&images["original"]["height"])),
            };
            (is_cdn(&gif.still) && is_cdn(&gif.preview) && is_cdn(&gif.mp4)).then_some(gif)
        })
        .collect();
    Ok(gifs)
}

/// One file from Giphy's CDN (a still, a preview, or the GIF to send).
pub async fn fetch(url: &str) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(is_cdn(url), "{}", trf!("不是 Giphy 的地址", "Not a Giphy address"));
    Ok(client()?.get(url).header("X-SignalPadding", padding()).send().await?.error_for_status()?.bytes().await?.to_vec())
}

#[cfg(test)]
mod tests {
    /// Live: trending through Signal's proxy, then one still from the CDN.
    /// `cargo test -p sr-app gif -- --ignored`
    #[test]
    #[ignore]
    fn trending_through_the_proxy() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let gifs = super::search(None, 0).await.expect("search");
            assert!(!gifs.is_empty());
            let still = super::fetch(&gifs[0].still).await.expect("still");
            assert!(still.starts_with(b"GIF8"), "a GIF still");
            println!("{} results; first still {} bytes", gifs.len(), still.len());
        });
    }
}
