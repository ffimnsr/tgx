//! Raw TL adapter for Telegram Desktop's public-posts Global Search flow.

use anyhow::{Context, Result};
use grammers_client::tl;
use grammers_client::Client;
use std::time::Duration;

use crate::api::search::PostsSearchFlood;
use crate::timeout::run_request;

/// Check how many free `channels.searchPosts` queries remain for the account.
pub async fn check_posts_search_flood(
    client: &Client,
    query: String,
    timeout: Option<Duration>,
) -> Result<PostsSearchFlood> {
    let query = query.trim();
    let response = run_request(
        timeout,
        "Posts search check timed out",
        client.invoke(&tl::functions::channels::CheckSearchPostsFlood {
            query: (!query.is_empty()).then(|| query.to_string()),
        }),
    )
    .await
    .context("Failed to check posts search limit")??;
    let tl::enums::SearchPostsFlood::Flood(flood) = response;
    Ok(PostsSearchFlood {
        query_is_free: flood.query_is_free,
        total_daily: flood.total_daily.max(0) as u32,
        remains: flood.remains.max(0) as u32,
        wait_till: flood.wait_till.map(i64::from),
        stars_amount: flood.stars_amount.max(0) as u64,
    })
}
