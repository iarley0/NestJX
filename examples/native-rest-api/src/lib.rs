use std::sync::RwLock;

use nestjx_native::{
    RouteEdgePolicy, RouteHandler, RouteRateLimit, RouteSpec, http::Method, prelude::*,
};
use serde::{Deserialize, Serialize};

/// Persisted item entity returned by `/api/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, OpenApiSchema)]
pub struct Item {
    pub id: u64,
    pub name: String,
}

/// Request payload for creating or updating an item.
///
/// Mirrors `examples/rest-api`'s `ValidationPipe({ whitelist: true, forbidNonWhitelisted: true })`
/// with `@IsString()` and `@Length(1, 80)`.
#[derive(Debug, Clone, Deserialize, OpenApiSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemDto {
    pub name: String,
}

impl Validate for ItemDto {
    fn validate(&self) -> Result<(), Vec<String>> {
        let len = self.name.chars().count();
        if (1..=80).contains(&len) {
            Ok(())
        } else {
            Err(vec![
                "name must be longer than or equal to 1 and shorter than or equal to 80 characters"
                    .to_owned(),
            ])
        }
    }
}

/// Query string parameters for `GET /api/items`.
#[derive(Debug, Default, Deserialize)]
pub struct ListItemsQuery {
    #[serde(default)]
    pub search: Vec<String>,
}

#[derive(Debug)]
struct ItemsState {
    items: Vec<Item>,
    next_id: u64,
}

impl Default for ItemsState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }
}

/// In-memory singleton service owning item CRUD state.
#[injectable]
#[derive(Debug)]
pub struct ItemsService {
    state: RwLock<ItemsState>,
}

impl ItemsService {
    /// Lists items, optionally filtering by a case-insensitive substring match.
    ///
    /// Empty `search` (`Some("")`) behaves identically to `None`, matching JS `!search`.
    pub fn list(&self, search: Option<&str>) -> Result<Vec<Item>, HttpError> {
        let state = self.state.read().map_err(|_| HttpError::internal())?;
        let needle = search
            .filter(|term| !term.is_empty())
            .map(str::to_lowercase);
        let results = state
            .items
            .iter()
            .filter(|item| {
                needle
                    .as_ref()
                    .is_none_or(|q| item.name.to_lowercase().contains(q))
            })
            .cloned()
            .collect();
        Ok(results)
    }

    /// Creates a new item with a 1-based auto-incrementing ID.
    pub fn create(&self, name: String) -> Result<Item, HttpError> {
        let mut state = self.state.write().map_err(|_| HttpError::internal())?;
        let item = Item {
            id: state.next_id,
            name,
        };
        state.next_id = state.next_id.saturating_add(1);
        state.items.push(item.clone());
        Ok(item)
    }

    /// Retrieves an item by ID or returns `404 Item not found`.
    pub fn get(&self, id: u64) -> Result<Item, HttpError> {
        let state = self.state.read().map_err(|_| HttpError::internal())?;
        state
            .items
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| HttpError::not_found("Item not found"))
    }

    /// Updates an existing item by ID or returns `404 Item not found`.
    pub fn update(&self, id: u64, name: String) -> Result<Item, HttpError> {
        let mut state = self.state.write().map_err(|_| HttpError::internal())?;
        let entry = state
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| HttpError::not_found("Item not found"))?;
        entry.name = name;
        Ok(entry.clone())
    }

    /// Deletes an existing item by ID or returns `404 Item not found`.
    pub fn remove(&self, id: u64) -> Result<(), HttpError> {
        let mut state = self.state.write().map_err(|_| HttpError::internal())?;
        let index = state
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| HttpError::not_found("Item not found"))?;
        state.items.remove(index);
        Ok(())
    }
}

/// REST controller mirroring `examples/rest-api`'s `ItemsController`.
#[injectable]
#[derive(Debug)]
pub struct ItemsController {
    items: Arc<ItemsService>,
}

#[controller("/items")]
impl ItemsController {
    /// List items with optional case-insensitive search filter.
    #[get]
    pub fn list(&self, Query(query): Query<ListItemsQuery>) -> Result<Json<Vec<Item>>, HttpError> {
        if query.search.len() > 1 {
            return Err(HttpError::bad_request("Provide only one search term"));
        }
        let search = query.search.first().map(String::as_str);
        self.items.list(search).map(Json)
    }

    /// Fetch a single item by ID.
    #[get(":id")]
    #[openapi(response = Item)]
    pub fn get(&self, Path(id): Path<u64>) -> Result<Json<Item>, HttpError> {
        self.items.get(id).map(Json)
    }

    /// Replace an item's name by ID.
    #[put(":id")]
    #[openapi(request = ItemDto, response = Item)]
    pub fn update(
        &self,
        Path(id): Path<u64>,
        Json(body): Json<ItemDto>,
    ) -> Result<Json<Item>, HttpError> {
        self.items.update(id, body.name).map(Json)
    }

    /// Delete an item by ID.
    #[delete(":id")]
    #[http_code(204)]
    pub fn remove(&self, Path(id): Path<u64>) -> Result<(), HttpError> {
        self.items.remove(id)
    }

    /// Create a new item.
    #[post]
    #[http_code(201)]
    #[header("X-Resource-Type", "item")]
    #[openapi(request = ItemDto, response = Item)]
    pub fn create(&self, Json(body): Json<ItemDto>) -> Result<Json<Item>, HttpError> {
        self.items.create(body.name).map(Json)
    }
}

/// Root application module registering `ItemsService` and `ItemsController`.
#[module(providers = [ItemsService], controllers = [ItemsController])]
#[derive(Debug)]
pub struct AppModule;

/// Optional `nestjx-edge` and HTTP compression runtime configuration.
#[derive(Debug, Default, Clone)]
pub struct AppEdgeConfig {
    pub jwt: Option<JwtConfig>,
    pub rate_limit: Option<RateLimitConfig>,
    pub cache: Option<CacheConfig>,
    pub compression: Option<CompressionConfig>,
}

/// Builds the default `native-rest-api` application (`/api` prefix + OpenAPI 3.1.0 at `/docs`).
pub fn build_app() -> Result<NestJxApp, AppError> {
    build_app_with_edge(AppEdgeConfig::default())
}

/// Builds the `native-rest-api` application with optional `nestjx-edge` layers
/// (JWT, rate limiting, response caching, and HTTP compression).
pub fn build_app_with_edge(edge: AppEdgeConfig) -> Result<NestJxApp, AppError> {
    let mut app = NestJxApp::create::<AppModule>()?
        .global_prefix("/api")
        .openapi(
            OpenApiConfig::new("NestJX Native REST API", env!("CARGO_PKG_VERSION"))
                .description("Pure-Rust NestJX REST API mirroring examples/rest-api")
                .schema::<Item>()
                .schema::<ItemDto>(),
        );

    if let Some(jwt) = edge.jwt {
        app = app.edge_jwt(jwt).route(RouteSpec {
            method: Method::GET,
            path: "/me".to_owned(),
            edge: RouteEdgePolicy {
                auth: Some(true),
                rate_limit: RouteRateLimit::Inherit,
                cache_ttl_ms: None,
                compression: None,
            },
            openapi: nestjx_native::OperationMeta {
                operation_id: "me".to_owned(),
                summary: Some("Inspect verified JWT claims".to_owned()),
                status_code: 200,
                requires_auth: true,
                ..Default::default()
            },
            handler: RouteHandler::new(|req| {
                Box::pin(async move {
                    match AuthClaims::<serde_json::Value>::from_request(&req) {
                        Ok(AuthClaims(claims)) => Json(claims).into_response(),
                        Err(err) => err.into_response(),
                    }
                })
            }),
        });
    }

    if let Some(rate_limit) = edge.rate_limit {
        app = app.edge_rate_limit(rate_limit);
    }

    if let Some(cache) = edge.cache {
        app = app.edge_cache(cache).route(RouteSpec {
            method: Method::GET,
            path: "/catalog".to_owned(),
            edge: RouteEdgePolicy {
                auth: Some(false),
                rate_limit: RouteRateLimit::Inherit,
                cache_ttl_ms: Some(5_000),
                compression: None,
            },
            openapi: nestjx_native::OperationMeta {
                operation_id: "catalog".to_owned(),
                summary: Some("Public cached catalog endpoint".to_owned()),
                status_code: 200,
                ..Default::default()
            },
            handler: RouteHandler::new(|_req| {
                Box::pin(async move {
                    Json(serde_json::json!({
                        "service": "native-rest-api",
                        "mode": "native-rust",
                        "items": ["alpha", "beta", "gamma"]
                    }))
                    .into_response()
                })
            }),
        });
    }

    if let Some(compression) = edge.compression {
        app = app.compression(compression);
    }

    Ok(app)
}
