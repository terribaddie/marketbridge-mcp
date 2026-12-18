use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::*,
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::facebook::{FacebookClient, ListingDetails, SearchParams};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Search terms, e.g. "Herman Miller Aeron".
    pub query: String,
    /// City or area, preferably "City, ST". Defaults to San Francisco, CA.
    #[serde(default = "default_location")]
    pub location: String,
    /// Search radius in miles (1-500). Defaults to 25.
    #[serde(default = "default_radius")]
    pub radius_miles: u32,
    /// Optional minimum price in dollars.
    pub min_price: Option<f64>,
    /// Optional maximum price in dollars.
    pub max_price: Option<f64>,
    /// Maximum results (1-24). Defaults to 20.
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Include sold, pending, and unavailable listings. Defaults to false.
    #[serde(default)]
    pub include_sold: bool,
}

fn default_location() -> String {
    "San Francisco, CA".into()
}
fn default_radius() -> u32 {
    25
}
fn default_limit() -> usize {
    20
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DetailsArgs {
    /// Numeric listing ID or a facebook.com/marketplace/item URL.
    pub listing_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeepSearchArgs {
    /// Plain-language search. Add a location with "near" or "in", e.g. "Aeron chair under $400 near Seattle".
    pub query: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FetchArgs {
    pub id: String,
}

#[derive(Clone)]
pub struct MarketplaceServer {
    client: FacebookClient,
    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl MarketplaceServer {
    pub fn new(client: FacebookClient) -> Self {
        Self {
            client,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Search live Facebook Marketplace listings by keyword and location. Read-only; no login, messaging, or purchasing. There is no application search quota, but Facebook may rate-limit abusive traffic."
    )]
    async fn search_marketplace(
        &self,
        Parameters(args): Parameters<SearchArgs>,
    ) -> Result<CallToolResult, McpError> {
        if args.query.trim().is_empty() {
            return Ok(tool_error("query must not be empty"));
        }
        if let (Some(min), Some(max)) = (args.min_price, args.max_price) {
            if min > max {
                return Ok(tool_error("min_price must not exceed max_price"));
            }
        }
        let params = SearchParams {
            query: args.query,
            location: args.location,
            radius_miles: args.radius_miles.clamp(1, 500),
            min_price: args.min_price,
            max_price: args.max_price,
            limit: args.limit.clamp(1, 24),
            include_sold: args.include_sold,
        };
        match self.client.search(params).await {
            Ok(result) => json_result(&result),
            Err(err) => Ok(tool_error(format!(
                "Facebook Marketplace search failed: {err:#}"
            ))),
        }
    }

    #[tool(
        description = "Fetch a Facebook Marketplace listing's description, photos, seller, condition, availability, location, and delivery information."
    )]
    async fn get_listing_details(
        &self,
        Parameters(args): Parameters<DetailsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let Some(id) = listing_id(&args.listing_id) else {
            return Ok(tool_error(
                "listing_id must be a numeric ID or Marketplace item URL",
            ));
        };
        match self.client.details(&id).await {
            Ok(result) => json_result(&result),
            Err(err) => Ok(tool_error(format!("Could not fetch listing {id}: {err:#}"))),
        }
    }

    #[tool(
        description = "Deep-research compatible Facebook Marketplace search. For precise filters, prefer search_marketplace."
    )]
    async fn search(
        &self,
        Parameters(args): Parameters<DeepSearchArgs>,
    ) -> Result<CallToolResult, McpError> {
        let params = natural_query(&args.query);
        match self.client.search(params).await {
            Ok(found) => {
                let results: Vec<_> = found.listings.iter().map(|l| serde_json::json!({
                    "id": format!("facebook:{}", l.id), "title": l.title,
                    "text": format!("{} · {}", l.price, l.location.as_deref().unwrap_or("location not shown")), "url": l.url
                })).collect();
                json_result(&serde_json::json!({"results": results}))
            }
            Err(err) => Ok(tool_error(format!(
                "Facebook Marketplace search failed: {err:#}"
            ))),
        }
    }

    #[tool(description = "Deep-research compatible fetch for an ID returned by search.")]
    async fn fetch(
        &self,
        Parameters(args): Parameters<FetchArgs>,
    ) -> Result<CallToolResult, McpError> {
        let raw = args.id.strip_prefix("facebook:").unwrap_or(&args.id);
        let Some(id) = listing_id(raw) else {
            return Ok(tool_error("id must be facebook:<numeric id>"));
        };
        match self.client.details(&id).await {
            Ok(details) => json_result(&fetch_shape(details)),
            Err(err) => Ok(tool_error(format!("Could not fetch listing {id}: {err:#}"))),
        }
    }
}

#[tool_handler]
impl ServerHandler for MarketplaceServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
                    .with_title("MarketBridge MCP"),
            )
            .with_instructions("Search Facebook Marketplace with search_marketplace, then call get_listing_details on promising listing IDs. Always include a city/state when the user provides one. This service is read-only and cannot contact sellers or buy items.")
    }
}

fn json_result<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message.into())])
}

fn listing_id(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches('/');
    let candidate = value
        .rsplit("/item/")
        .next()
        .unwrap_or(value)
        .split(['/', '?'])
        .next()
        .unwrap_or("");
    candidate
        .chars()
        .all(|c| c.is_ascii_digit())
        .then(|| candidate.to_string())
        .filter(|s| !s.is_empty())
}

fn natural_query(input: &str) -> SearchParams {
    let lower = input.to_lowercase();
    let location = [" near ", " in "]
        .iter()
        .find_map(|needle| {
            lower
                .rfind(needle)
                .map(|i| input[i + needle.len()..].trim().to_string())
        })
        .unwrap_or_else(default_location);
    let max_price = lower
        .find("under $")
        .and_then(|i| input[i + 7..].split_whitespace().next())
        .and_then(|s| {
            s.trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
                .parse()
                .ok()
        });
    let query = [" near ", " in ", " under $"]
        .iter()
        .filter_map(|n| lower.find(n))
        .min()
        .map(|i| input[..i].trim())
        .unwrap_or(input)
        .to_string();
    SearchParams {
        query,
        location,
        radius_miles: 25,
        min_price: None,
        max_price,
        limit: 20,
        include_sold: false,
    }
}

fn fetch_shape(details: ListingDetails) -> serde_json::Value {
    serde_json::json!({
        "id": format!("facebook:{}", details.id),
        "title": details.title.clone().unwrap_or_else(|| format!("Facebook Marketplace listing {}", details.id)),
        "text": serde_json::to_string_pretty(&details).unwrap_or_default(),
        "url": details.url,
        "metadata": {"marketplace": "facebook", "images": details.images}
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_id_and_url() {
        assert_eq!(listing_id("facebook:123"), None);
        assert_eq!(listing_id("123"), Some("123".into()));
        assert_eq!(
            listing_id("https://www.facebook.com/marketplace/item/456/?ref=x"),
            Some("456".into())
        );
    }
    #[test]
    fn parses_natural_query() {
        let p = natural_query("Aeron chair under $400 near Seattle, WA");
        assert_eq!(p.query, "Aeron chair");
        assert_eq!(p.max_price, Some(400.0));
        assert_eq!(p.location, "Seattle, WA");
    }
}
