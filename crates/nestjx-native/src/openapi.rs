use std::collections::BTreeMap;

use http::Method;
use serde_json::{Map, Value, json};

/// Describes a DTO schema for OpenAPI 3.1.0 document generation.
pub trait OpenApiSchema {
    #[must_use]
    fn schema_name() -> &'static str;

    #[must_use]
    fn openapi_schema() -> Value;
}

/// Per-operation OpenAPI metadata collected by `#[controller]` and extractors.
#[derive(Debug, Clone)]
pub struct OperationMeta {
    pub operation_id: String,
    pub summary: Option<String>,
    pub status_code: u16,
    pub has_json_body: bool,
    pub requires_auth: bool,
    pub path_param_types: Vec<String>,
    pub response_headers: Vec<(String, String)>,
    pub request_schema_name: Option<String>,
    pub response_schema_name: Option<String>,
    pub component_schemas: Vec<(String, Value)>,
}

impl Default for OperationMeta {
    fn default() -> Self {
        Self {
            operation_id: String::new(),
            summary: None,
            status_code: 200,
            has_json_body: false,
            requires_auth: false,
            path_param_types: Vec::new(),
            response_headers: Vec::new(),
            request_schema_name: None,
            response_schema_name: None,
            component_schemas: Vec::new(),
        }
    }
}

/// Configuration for OpenAPI 3.1.0 spec and Swagger UI documentation endpoints.
#[derive(Debug, Clone)]
pub struct OpenApiConfig {
    pub title: String,
    pub version: String,
    pub description: Option<String>,
    pub docs_path: String,
    pub spec_path: String,
    pub schemas: BTreeMap<String, Value>,
}

impl Default for OpenApiConfig {
    fn default() -> Self {
        Self {
            title: "NestJX API".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: None,
            docs_path: "/docs".to_owned(),
            spec_path: "/docs/openapi.json".to_owned(),
            schemas: BTreeMap::new(),
        }
    }
}

impl OpenApiConfig {
    /// Creates an OpenAPI configuration with the given title and version.
    #[must_use]
    pub fn new(title: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            version: version.into(),
            ..Self::default()
        }
    }

    /// Sets an API description rendered in Swagger UI.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Overrides the Swagger UI HTML path (default `"/docs"`).
    #[must_use]
    pub fn docs_path(mut self, path: impl Into<String>) -> Self {
        self.docs_path = path.into();
        self
    }

    /// Overrides the OpenAPI JSON path (default `"/docs/openapi.json"`).
    #[must_use]
    pub fn spec_path(mut self, path: impl Into<String>) -> Self {
        self.spec_path = path.into();
        self
    }

    /// Registers a reusable schema component under `components.schemas`.
    #[must_use]
    pub fn schema<T: OpenApiSchema>(mut self) -> Self {
        self.schemas
            .insert(T::schema_name().to_owned(), T::openapi_schema());
        self
    }
}

/// Indicator for whether global JWT edge authentication is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtMode {
    Disabled,
    Enabled,
}

/// Normalized route entry passed into the OpenAPI 3.1.0 builder.
#[derive(Debug)]
pub struct DocumentedRoute<'a> {
    pub method: &'a Method,
    pub path: &'a str,
    pub auth_override: Option<bool>,
    pub openapi: &'a OperationMeta,
}

/// Generates an OpenAPI `3.1.0` JSON document from registered routes and config.
#[must_use]
pub fn build_openapi_document(
    config: &OpenApiConfig,
    routes: &[DocumentedRoute<'_>],
    jwt_mode: JwtMode,
) -> Value {
    let mut schemas = config.schemas.clone();
    let mut paths: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let mut any_auth = matches!(jwt_mode, JwtMode::Enabled);

    for route in routes {
        for (name, schema) in &route.openapi.component_schemas {
            schemas.insert(name.clone(), schema.clone());
        }

        let mut operation = Map::new();
        if !route.openapi.operation_id.is_empty() {
            operation.insert(
                "operationId".to_owned(),
                Value::String(route.openapi.operation_id.clone()),
            );
        }
        if let Some(summary) = &route.openapi.summary {
            operation.insert("summary".to_owned(), Value::String(summary.clone()));
        }

        let path_params = extract_path_params(route.path);
        if !path_params.is_empty() {
            let params: Vec<Value> = path_params
                .into_iter()
                .enumerate()
                .map(|(idx, name)| {
                    let schema_type = route
                        .openapi
                        .path_param_types
                        .get(idx)
                        .map_or("string", String::as_str);
                    json!({
                        "name": name,
                        "in": "path",
                        "required": true,
                        "schema": { "type": schema_type }
                    })
                })
                .collect();
            operation.insert("parameters".to_owned(), Value::Array(params));
        }

        if route.openapi.has_json_body || route.openapi.request_schema_name.is_some() {
            let schema = route.openapi.request_schema_name.as_ref().map_or_else(
                || json!({ "type": "object" }),
                |name| json!({ "$ref": format!("#/components/schemas/{name}") }),
            );
            operation.insert(
                "requestBody".to_owned(),
                json!({
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": schema
                        }
                    }
                }),
            );
        }

        let status_key = route.openapi.status_code.to_string();
        let mut response_obj = Map::new();
        response_obj.insert(
            "description".to_owned(),
            Value::String(status_description(route.openapi.status_code).to_owned()),
        );
        if !route.openapi.response_headers.is_empty() {
            let mut hdrs = Map::new();
            for (name, example) in &route.openapi.response_headers {
                hdrs.insert(
                    name.clone(),
                    json!({
                        "schema": { "type": "string" },
                        "example": example
                    }),
                );
            }
            response_obj.insert("headers".to_owned(), Value::Object(hdrs));
        }
        if route.openapi.status_code != 204 {
            let schema = route.openapi.response_schema_name.as_ref().map_or_else(
                || json!({}),
                |name| json!({ "$ref": format!("#/components/schemas/{name}") }),
            );
            response_obj.insert(
                "content".to_owned(),
                json!({
                    "application/json": {
                        "schema": schema
                    }
                }),
            );
        }

        let mut responses = Map::new();
        responses.insert(status_key, Value::Object(response_obj));
        operation.insert("responses".to_owned(), Value::Object(responses));

        let is_protected = match route.auth_override {
            Some(true) => true,
            Some(false) => false,
            None => matches!(jwt_mode, JwtMode::Enabled) || route.openapi.requires_auth,
        };
        if is_protected {
            any_auth = true;
            operation.insert("security".to_owned(), json!([{ "bearerAuth": [] }]));
        }

        let method_key = route.method.as_str().to_ascii_lowercase();
        paths
            .entry(route.path.to_owned())
            .or_default()
            .insert(method_key, Value::Object(operation));
    }

    let mut info = Map::new();
    info.insert("title".to_owned(), Value::String(config.title.clone()));
    info.insert("version".to_owned(), Value::String(config.version.clone()));
    if let Some(description) = &config.description {
        info.insert("description".to_owned(), Value::String(description.clone()));
    }

    let mut paths_obj = Map::new();
    for (path, methods) in paths {
        let mut method_map = Map::new();
        for (method, op) in methods {
            method_map.insert(method, op);
        }
        paths_obj.insert(path, Value::Object(method_map));
    }

    let mut doc = Map::new();
    doc.insert("openapi".to_owned(), Value::String("3.1.0".to_owned()));
    doc.insert("info".to_owned(), Value::Object(info));
    doc.insert("paths".to_owned(), Value::Object(paths_obj));

    let mut components = Map::new();
    if !schemas.is_empty() {
        let mut schema_map = Map::new();
        for (name, schema) in schemas {
            schema_map.insert(name, schema);
        }
        components.insert("schemas".to_owned(), Value::Object(schema_map));
    }
    if any_auth {
        components.insert(
            "securitySchemes".to_owned(),
            json!({
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "JWT"
                }
            }),
        );
    }
    if !components.is_empty() {
        doc.insert("components".to_owned(), Value::Object(components));
    }

    Value::Object(doc)
}

/// Renders the Swagger UI HTML page pointing at `spec_path`.
#[must_use]
pub fn swagger_ui_html(title: &str, spec_path: &str) -> String {
    let escaped_title = escape_html(title);
    let spec_json =
        serde_json::to_string(spec_path).unwrap_or_else(|_| "\"/docs/openapi.json\"".to_owned());
    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
           <meta charset=\"utf-8\">\n\
           <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
           <title>{escaped_title} - Swagger UI</title>\n\
           <link rel=\"stylesheet\" href=\"https://unpkg.com/swagger-ui-dist@5/swagger-ui.css\">\n\
         </head>\n\
         <body>\n\
           <div id=\"swagger-ui\"></div>\n\
           <script src=\"https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js\"></script>\n\
           <script>\n\
             window.onload = function () {{\n\
               window.ui = SwaggerUIBundle({{\n\
                 url: {spec_json},\n\
                 dom_id: '#swagger-ui',\n\
                 presets: [SwaggerUIBundle.presets.apis]\n\
               }});\n\
             }};\n\
           </script>\n\
         </body>\n\
         </html>\n"
    )
}

fn extract_path_params(path: &str) -> Vec<&str> {
    path.split('/')
        .filter_map(|segment| segment.strip_prefix('{')?.strip_suffix('}'))
        .filter(|name| !name.is_empty())
        .collect()
}

fn status_description(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        _ => "Response",
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}
