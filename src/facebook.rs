use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{sync::Mutex, time::Instant};
use url::Url;

const BASE: &str = "https://www.facebook.com";
// Marketplace web operations can change independently of this server.
const CITY_LOOKUP: &str = "5585904654783609";
const LISTING_SEARCH: &str = "27517490627932547";
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(90);

#[derive(Clone)]
pub struct FacebookClient {
    http: Client,
    next_request: Arc<Mutex<Instant>>,
    results: Arc<Mutex<HashMap<String, (Instant, SearchResult)>>>,
    interval: Duration,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchParams {
    pub query: String,
    pub location: String,
    pub radius_miles: u32,
    pub min_price: Option<f64>,
    pub max_price: Option<f64>,
    pub limit: usize,
    pub include_sold: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchResult {
    pub marketplace: &'static str,
    pub query: String,
    pub requested_location: String,
    pub resolved_location: String,
    pub total_found: usize,
    pub listings: Vec<Listing>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Listing {
    pub id: String,
    pub title: String,
    pub price: String,
    pub price_numeric: Option<f64>,
    pub currency: Option<String>,
    pub location: Option<String>,
    pub url: String,
    pub images: Vec<String>,
    pub seller: Option<String>,
    pub availability: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ListingDetails {
    pub id: String,
    pub title: Option<String>,
    pub price: Option<String>,
    pub price_numeric: Option<f64>,
    pub original_price: Option<String>,
    pub condition: Option<String>,
    pub description: Option<String>,
    pub images: Vec<String>,
    pub location: Option<String>,
    pub seller: Option<String>,
    pub delivery_types: Vec<String>,
    pub shipping_offered: Option<bool>,
    pub availability: Option<String>,
    pub listed_at_unix: Option<i64>,
    pub url: String,
}

impl FacebookClient {
    pub fn from_env() -> anyhow::Result<Self> {
        let timeout = env_number("FACEBOOK_TIMEOUT_SECONDS", 15);
        let interval = Duration::from_millis(env_number("FACEBOOK_MIN_INTERVAL_MS", 750));
        let http = Client::builder()
            .timeout(Duration::from_secs(timeout))
            .http1_only()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
            .build()?;
        Ok(Self {
            http,
            next_request: Arc::new(Mutex::new(Instant::now())),
            results: Arc::new(Mutex::new(HashMap::new())),
            interval,
        })
    }

    pub async fn search(&self, params: SearchParams) -> anyhow::Result<SearchResult> {
        let key = serde_json::to_string(&params)?;
        if let Some((_, result)) = self
            .results
            .lock()
            .await
            .get(&key)
            .filter(|(at, _)| at.elapsed() < CACHE_TTL)
        {
            return Ok(result.clone());
        }

        let (location, listings, note) = self.search_uncached(&params).await?;
        let result = SearchResult {
            marketplace: "facebook",
            query: params.query,
            requested_location: params.location,
            resolved_location: location,
            total_found: listings.len(),
            listings,
            note: note.into(),
        };
        let mut cache = self.results.lock().await;
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if cache.len() >= 200
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key, (Instant::now(), result.clone()));
        Ok(result)
    }

    async fn search_uncached(
        &self,
        params: &SearchParams,
    ) -> anyhow::Result<(String, Vec<Listing>, &'static str)> {
        let slug =
            place_slug(&params.location).context("Enter a city or a Marketplace city page ID")?;
        let city = if slug.bytes().all(|ch| ch.is_ascii_digit()) {
            None
        } else {
            let lookup = self.web_query(CITY_LOOKUP, json!({
                "params": {"caller": "MARKETPLACE", "page_category": ["CITY"], "query": params.location}
            })).await;
            match lookup {
                Ok(response) => matching_city(&response, &params.location),
                Err(error) if upstream_blocked(&error) => return Err(error),
                Err(error) => {
                    tracing::debug!(%error, "Marketplace city lookup unavailable");
                    None
                }
            }
        };

        let mut structured = None;
        if let Some(city) = &city {
            match self
                .web_query(LISTING_SEARCH, market_request(params, city))
                .await
            {
                Ok(data) => {
                    if let Some(feed) = data.pointer("/data/marketplace_search/feed_units") {
                        let (listings, complete) = structured_results(feed, params);
                        tracing::debug!(
                            usable_results = listings.len(),
                            complete,
                            "Marketplace structured search returned a feed"
                        );
                        if complete {
                            return Ok((
                                city.name.clone(),
                                listings,
                                "Results come from Facebook's logged-out Marketplace search.",
                            ));
                        }
                        if !listings.is_empty() {
                            structured = Some(listings);
                        }
                    } else {
                        tracing::debug!("Marketplace structured search returned no readable feed");
                    }
                }
                Err(error) if upstream_blocked(&error) => return Err(error),
                Err(error) => tracing::debug!(%error, "Marketplace structured search unavailable"),
            }
        }

        let route = city
            .as_ref()
            .map_or(slug.as_str(), |city| city.page_id.as_str());
        match self.search_page(params, route).await {
            Ok(page) => {
                let listings = filtered_listings(page.cards.iter(), params);
                if structured
                    .as_ref()
                    .is_none_or(|prior| listings.len() >= prior.len())
                {
                    return Ok((
                        page.location,
                        listings,
                        "Results come from the public Marketplace search page and may be incomplete.",
                    ));
                }
            }
            Err(error) if structured.is_none() || upstream_blocked(&error) => return Err(error),
            Err(error) => tracing::debug!(%error, "Marketplace search page unavailable"),
        }
        Ok((
            city.context("Marketplace city missing")?.name,
            structured.context("No readable Marketplace results")?,
            "Facebook returned a partial batch of results.",
        ))
    }

    async fn web_query(&self, operation: &str, variables: Value) -> anyhow::Result<Value> {
        self.pace().await;
        let response = self
            .http
            .post(format!("{BASE}/api/graphql/"))
            .header("sec-fetch-site", "same-origin")
            .form(&[("doc_id", operation), ("variables", &variables.to_string())])
            .send()
            .await?
            .error_for_status()?;
        let bytes = read_body(response).await?;
        serde_json::from_slice(&bytes).context("Marketplace web response was not JSON")
    }

    async fn search_page(&self, params: &SearchParams, place: &str) -> anyhow::Result<SearchPage> {
        let mut url = Url::parse(&format!("{BASE}/marketplace/{place}/search"))?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("query", &params.query);
            query.append_pair("radius", &radius_km(params.radius_miles).to_string());
            for (name, value) in [
                ("minPrice", params.min_price),
                ("maxPrice", params.max_price),
            ] {
                if let Some(value) = value {
                    query.append_pair(name, &value.to_string());
                }
            }
        }

        let (final_url, html) = self.page(url).await?;
        let route: Vec<_> = final_url
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        if !matches!(route.as_slice(), ["marketplace", location, "search"] if *location != "category")
        {
            bail!(
                "Facebook has no public Marketplace search page for '{}'. Try a nearby city or its Marketplace city page ID.",
                params.location
            );
        }
        let page = search_payload(&html)
            .context("Facebook's public search page did not include a location and result feed")?;
        if !location_matches(&params.location, &page.location) {
            bail!(
                "Facebook opened '{}', which does not match '{}'. Try its Marketplace city page ID.",
                page.location,
                params.location
            );
        }
        Ok(page)
    }

    pub async fn details(&self, listing_id: &str) -> anyhow::Result<ListingDetails> {
        let url = item_url(listing_id);
        let (final_url, html) = self.page(Url::parse(&url)?).await?;
        let expected_path = format!("/marketplace/item/{listing_id}");
        if final_url.path().trim_end_matches('/') != expected_path {
            bail!("Facebook redirected away from listing {listing_id}");
        }
        listing_payload(&html, listing_id)
            .context("Facebook's public item page did not expose any listing details")
    }

    async fn pace(&self) {
        let mut next = self.next_request.lock().await;
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + self.interval;
    }

    async fn page(&self, url: Url) -> anyhow::Result<(Url, String)> {
        self.pace().await;
        let response = self
            .http
            .get(url)
            .header("accept", "text/html,application/xhtml+xml,*/*;q=0.8")
            .header("accept-language", "en-US,en;q=0.9")
            .header("sec-fetch-dest", "document")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-site", "none")
            .header("sec-fetch-user", "?1")
            .send()
            .await?
            .error_for_status()?;
        let final_url = response.url().clone();
        let bytes = read_body(response).await?;
        Ok((
            final_url,
            String::from_utf8(bytes).context("Marketplace page was not UTF-8")?,
        ))
    }
}

async fn read_body(mut response: reqwest::Response) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > MAX_PAGE_BYTES {
            bail!("Marketplace response exceeded the page size limit");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn upstream_blocked(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .and_then(reqwest::Error::status)
        .is_some_and(|status| matches!(status.as_u16(), 401 | 403 | 429))
}

struct MarketCity {
    name: String,
    page_id: String,
    lat: f64,
    lon: f64,
}

fn matching_city(response: &Value, requested: &str) -> Option<MarketCity> {
    response
        .pointer("/data/city_street_search/street_results/edges")?
        .as_array()?
        .iter()
        .find_map(|edge| {
            let node = edge.get("node")?;
            if node.get("subtitle")?.as_str()? != "City" {
                return None;
            }
            let name = text_field(node, "/single_line_address")?;
            let page_id = text_field(node, "/page/id")?;
            if !location_matches(requested, &name) || !page_id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(MarketCity {
                name,
                page_id,
                lat: node.pointer("/location/latitude")?.as_f64()?,
                lon: node.pointer("/location/longitude")?.as_f64()?,
            })
        })
}

fn radius_km(miles: u32) -> u32 {
    (f64::from(miles) * 1.609344).round() as u32
}

fn market_request(params: &SearchParams, city: &MarketCity) -> Value {
    let cents = |price: f64| (price * 100.0).round() as u64;
    let coordinates = json!({"latitude": city.lat, "longitude": city.lon});
    let filters = json!({
        "filter_location_latitude": city.lat,
        "filter_location_longitude": city.lon,
        "filter_radius_km": radius_km(params.radius_miles),
        "filter_price_lower_bound": params.min_price.map_or(0, cents),
        "filter_price_upper_bound": params.max_price.map_or(214_748_364_700, cents),
        "commerce_enable_local_pickup": true,
        "commerce_enable_shipping": true,
        "commerce_search_and_rp_available": true,
        "commerce_search_and_rp_category_id": [],
        "commerce_search_and_rp_condition": null,
        "commerce_search_and_rp_ctime_days": null
    });
    json!({
        "buyLocation": coordinates,
        "count": params.limit.min(24),
        "cursor": null,
        "contextual_data": null,
        "params": {
            "bqf": {"callsite": "COMMERCE_MKTPLACE_WWW", "query": params.query},
            "browse_request_params": filters,
            "custom_request_params": {
                "surface": "SEARCH",
                "search_vertical": "C2C",
                "serp_landing_settings": {"virtual_category_id": ""},
                "contextual_filters": [],
                "virtual_contextual_filters": [],
                "browse_context": null,
                "referral_code": null,
                "referral_ui_component": null,
                "saved_search_strid": null,
                "seo_url": null
            }
        },
        "savedSearchID": null,
        "savedSearchQuery": params.query,
        "scale": 2,
        "shouldDeferNonCritical": false,
        "shouldIncludePopularSearches": false,
        "topicPageParams": {"location_id": null, "url": null},
        "__relay_internal__pv__GHLShouldChangeMarketplaceSponsoredDataFieldNamerelayprovider": true
    })
}

fn structured_results(feed: &Value, params: &SearchParams) -> (Vec<Listing>, bool) {
    let Some(edges) = feed.get("edges").and_then(Value::as_array) else {
        return (Vec::new(), false);
    };
    let listings = filtered_listings(
        edges
            .iter()
            .filter_map(|edge| edge.pointer("/node/listing")),
        params,
    );
    let more = feed
        .pointer("/page_info/has_next_page")
        .and_then(Value::as_bool)
        == Some(true);
    let explicit_empty = !more
        && edges.iter().any(|edge| {
            edge.pointer("/node/__typename").and_then(Value::as_str)
                == Some("MarketplaceSearchFeedNoResults")
        });
    let enough = listings.len() >= params.limit.min(5);
    (listings, enough || explicit_empty)
}

fn filtered_listings<'a>(
    cards: impl Iterator<Item = &'a Value>,
    params: &SearchParams,
) -> Vec<Listing> {
    let mut seen = HashSet::new();
    cards
        .filter_map(search_card)
        .filter(|listing| {
            params.include_sold
                || matches!(listing.availability.as_deref(), None | Some("available"))
        })
        .filter(
            |listing| match (params.min_price, params.max_price, listing.price_numeric) {
                (None, None, _) => true,
                (min, max, Some(price)) => {
                    min.is_none_or(|v| price >= v) && max.is_none_or(|v| price <= v)
                }
                _ => false,
            },
        )
        .filter(|listing| seen.insert(listing.id.clone()))
        .take(params.limit)
        .collect()
}

fn env_number(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn item_url(id: &str) -> String {
    format!("{BASE}/marketplace/item/{id}")
}

fn normalized(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn place_slug(location: &str) -> Option<String> {
    let city = normalized(location.split(',').next()?);
    match city.as_str() {
        "" | "category" => None,
        "sf" => Some("sanfrancisco".into()),
        "nyc" | "newyork" | "newyorkcity" => Some("nyc".into()),
        "la" => Some("losangeles".into()),
        _ => Some(city),
    }
}

fn location_matches(requested: &str, displayed: &str) -> bool {
    let mut requested = requested.split(',').map(str::trim);
    let city = requested.next().unwrap_or_default();
    if !city.is_empty() && city.bytes().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let mut displayed = displayed.split(',').map(str::trim);
    let actual_city = displayed.next().unwrap_or_default();
    let same_city = place_slug(city) == place_slug(actual_city);
    same_city
        && requested.next().is_none_or(|region| {
            displayed
                .next()
                .is_some_and(|actual| region_name(region) == region_name(actual))
        })
}

fn region_name(region: &str) -> String {
    let code = normalized(region);
    // Marketplace usually spells out state names even when the caller sends an abbreviation.
    const REGIONS: &str = "al:alabama ak:alaska az:arizona ar:arkansas ca:california co:colorado ct:connecticut de:delaware dc:districtofcolumbia fl:florida ga:georgia hi:hawaii id:idaho il:illinois in:indiana ia:iowa ks:kansas ky:kentucky la:louisiana me:maine md:maryland ma:massachusetts mi:michigan mn:minnesota ms:mississippi mo:missouri mt:montana ne:nebraska nv:nevada nh:newhampshire nj:newjersey nm:newmexico ny:newyork nc:northcarolina nd:northdakota oh:ohio ok:oklahoma or:oregon pa:pennsylvania ri:rhodeisland sc:southcarolina sd:southdakota tn:tennessee tx:texas ut:utah vt:vermont va:virginia wa:washington wv:westvirginia wi:wisconsin wy:wyoming ab:alberta bc:britishcolumbia mb:manitoba nb:newbrunswick nl:newfoundlandandlabrador ns:novascotia nt:northwestterritories nu:nunavut on:ontario pe:princeedwardisland qc:quebec sk:saskatchewan yt:yukon";
    REGIONS
        .split_whitespace()
        .filter_map(|item| item.split_once(':'))
        .find_map(|(short, long)| (short == code).then(|| long.to_owned()))
        .unwrap_or(code)
}

// JSON scripts are a public page's hydration data. Parse each script as a complete
// document so unrelated scripts, escaped text and nested objects stay separate.
fn page_documents(html: &str) -> impl Iterator<Item = Value> + '_ {
    html.split("<script").skip(1).filter_map(|script| {
        let (attributes, rest) = script.split_once('>')?;
        if !(attributes.contains("type=\"application/json\"")
            || attributes.contains("type='application/json'"))
        {
            return None;
        }
        let (body, _) = rest.split_once("</script>")?;
        serde_json::from_str(body).ok()
    })
}

fn visit(value: &Value, callback: &mut impl FnMut(&Value)) {
    callback(value);
    match value {
        Value::Array(items) => items.iter().for_each(|child| visit(child, callback)),
        Value::Object(fields) => fields.values().for_each(|child| visit(child, callback)),
        _ => {}
    }
}

struct SearchPage {
    location: String,
    cards: Vec<Value>,
}

fn search_payload(html: &str) -> Option<SearchPage> {
    let mut location = None;
    let mut cards = None;
    for document in page_documents(html) {
        visit(&document, &mut |node| {
            if location.is_none() {
                location = text_field(node, "/buy_location/display_name");
            }
            if let Some(edges) = node
                .pointer("/marketplace_search/feed_units/edges")
                .and_then(Value::as_array)
            {
                let found: Vec<_> = edges
                    .iter()
                    .filter_map(|edge| edge.pointer("/node/listing").filter(|v| v.is_object()))
                    .cloned()
                    .collect();
                if cards
                    .as_ref()
                    .is_none_or(|best: &Vec<Value>| found.len() > best.len())
                {
                    cards = Some(found);
                }
            }
        });
    }
    Some(SearchPage {
        location: location?,
        cards: cards?,
    })
}

fn search_card(item: &Value) -> Option<Listing> {
    let id = text_field(item, "/id")?;
    if !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let title = text_field(item, "/marketplace_listing_title")?;
    let (price, price_numeric, currency) = item_price(item, "listing_price");
    Some(Listing {
        url: item_url(&id),
        id,
        title,
        price: price.unwrap_or_else(|| "Price not listed".into()),
        price_numeric,
        currency,
        location: text_field(item, "/location/reverse_geocode/city_page/display_name")
            .or_else(|| text_field(item, "/location/reverse_geocode/city")),
        images: text_field(item, "/primary_listing_photo/image/uri")
            .into_iter()
            .collect(),
        seller: text_field(item, "/marketplace_listing_seller/name"),
        availability: item_status(item),
    })
}

fn listing_payload(html: &str, id: &str) -> Option<ListingDetails> {
    let mut fields = serde_json::Map::new();
    for document in page_documents(html) {
        visit(&document, &mut |node| {
            if let Some(target) = node
                .pointer("/marketplace_product_details_page/target")
                .and_then(Value::as_object)
                && target
                    .get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|value| value == id)
            {
                for (name, value) in target {
                    if !value.is_null() {
                        fields.insert(name.clone(), value.clone());
                    }
                }
            }
        });
    }

    if fields.is_empty() {
        return None;
    }
    let item = Value::Object(fields);
    let (price, price_numeric, _) = item_price(&item, "listing_price");
    let (original_price, _, _) = item_price(&item, "strikethrough_price");
    let images = item["listing_photos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|photo| text_field(photo, "/image/uri"))
        .collect();
    let condition = item["attribute_data"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|field| {
            field["attribute_name"]
                .as_str()
                .is_some_and(|key| key.eq_ignore_ascii_case("condition"))
        })
        .and_then(|field| text_field(field, "/label").or_else(|| text_field(field, "/value")));
    Some(ListingDetails {
        id: id.to_owned(),
        url: item_url(id),
        title: text_field(&item, "/marketplace_listing_title"),
        price,
        price_numeric,
        original_price,
        condition,
        description: text_field(&item, "/redacted_description/text"),
        images,
        location: text_field(&item, "/location_text/text"),
        seller: text_field(&item, "/marketplace_listing_seller/name"),
        delivery_types: item["delivery_types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        shipping_offered: item["is_shipping_offered"].as_bool(),
        availability: item_status(&item),
        listed_at_unix: item["creation_time"].as_i64(),
    })
}

fn text_field(data: &Value, key: &str) -> Option<String> {
    data.pointer(key)?
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

fn item_status(item: &Value) -> Option<String> {
    let title = item["marketplace_listing_title"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let status = if item["is_sold"].as_bool() == Some(true)
        || title.trim_start().starts_with("[sold]")
    {
        "sold"
    } else if item["is_pending"].as_bool() == Some(true) {
        "pending"
    } else if item["is_hidden"].as_bool() == Some(true) || item["is_live"].as_bool() == Some(false)
    {
        "unavailable"
    } else if item["is_live"].as_bool() == Some(true) || item["is_sold"].as_bool() == Some(false) {
        "available"
    } else {
        return None;
    };
    Some(status.to_owned())
}

fn item_price(item: &Value, key: &str) -> (Option<String>, Option<f64>, Option<String>) {
    let price = &item[key];
    let amount = price["amount"]
        .as_f64()
        .or_else(|| price["amount"].as_str()?.parse().ok());
    let currency = price["currency"].as_str().map(str::to_owned);
    let formatted = text_field(price, "/formatted_amount").or_else(|| {
        let amount = amount?;
        Some(
            format!("{amount:.2} {}", currency.as_deref().unwrap_or_default())
                .trim_end()
                .to_owned(),
        )
    });
    let numeric = amount.or_else(|| formatted.as_deref().and_then(display_amount));
    let currency = currency.or_else(|| {
        let formatted = formatted.as_deref()?;
        formatted
            .split_whitespace()
            .find(|word| word.len() == 3 && word.bytes().all(|c| c.is_ascii_uppercase()))
            .map(str::to_owned)
            .or_else(|| {
                [('$', "USD"), ('€', "EUR"), ('£', "GBP")]
                    .into_iter()
                    .find_map(|(symbol, code)| formatted.contains(symbol).then(|| code.to_owned()))
            })
    });
    (formatted, numeric, currency)
}

fn display_amount(formatted: &str) -> Option<f64> {
    if formatted.trim().eq_ignore_ascii_case("free") {
        return Some(0.0);
    }
    let mut number = String::new();
    let fraction = formatted.rfind(['.', ',']).filter(|&i| {
        let trailing_digits = formatted[i + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        (1..=2).contains(&trailing_digits)
    });
    for (index, ch) in formatted.char_indices() {
        if ch.is_ascii_digit() {
            number.push(ch);
        } else if Some(index) == fraction {
            number.push('.');
        }
    }
    number.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_lookup_does_not_pick_a_same_named_city_in_another_state() {
        let response = json!({"data":{"city_street_search":{"street_results":{"edges":[
            {"node":{"subtitle":"City","single_line_address":"Portland, Oregon","page":{"id":"10"},"location":{"latitude":45.5,"longitude":-122.6}}},
            {"node":{"subtitle":"City","single_line_address":"Portland, Maine","page":{"id":"20"},"location":{"latitude":43.7,"longitude":-70.3}}}
        ]}}}});
        assert_eq!(
            matching_city(&response, "Portland, ME").unwrap().page_id,
            "20"
        );
        assert!(matching_city(&response, "Portland, IL").is_none());
    }

    #[test]
    fn sparse_structured_feed_leaves_room_for_the_page_fallback() {
        let params = SearchParams {
            query: "desk".into(),
            location: "Portland, ME".into(),
            radius_miles: 25,
            min_price: None,
            max_price: Some(100.0),
            limit: 5,
            include_sold: false,
        };
        let feed = json!({
            "page_info":{"has_next_page":true},
            "edges":[{"node":{"listing":{
                "id":"12","marketplace_listing_title":"Desk",
                "listing_price":{"formatted_amount":"$50"}
            }}}]
        });
        let (listings, complete) = structured_results(&feed, &params);
        assert_eq!(listings.len(), 1);
        assert!(!complete);
    }

    #[test]
    fn reads_search_data_from_complete_json_script() {
        let page = r#"<script type="application/json">{"buy_location":{"display_name":"Chicago, Illinois"},"nested":{"marketplace_search":{"feed_units":{"edges":[{"node":{"listing":{"id":"12","marketplace_listing_title":"Desk [solid wood]","listing_price":{"formatted_amount":"$49.95"}}}}]}}}}</script>"#;
        let page = search_payload(page).unwrap();
        assert!(location_matches("Chicago, IL", &page.location));
        assert!(!location_matches("Chicago, OH", &page.location));
        let listing = search_card(&page.cards[0]).unwrap();
        assert_eq!(listing.price_numeric, Some(49.95));
    }

    #[test]
    fn merges_public_item_fragments() {
        let page = r#"<script type="application/json">{"marketplace_product_details_page":{"target":{"id":"12","marketplace_listing_title":"Desk"}}}</script>
<script type="application/json">{"marketplace_product_details_page":{"target":{"id":"12","listing_photos":[{"image":{"uri":"https://example.com/desk.jpg"}}]}}}</script>"#;
        let details = listing_payload(page, "12").unwrap();
        assert_eq!(details.title.as_deref(), Some("Desk"));
        assert_eq!(details.images.len(), 1);
        assert!(listing_payload(page, "13").is_none());
    }
}
