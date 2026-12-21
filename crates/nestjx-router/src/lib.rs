use std::collections::HashMap;

use http::{Method, Uri};
use nestjx_core::{Error, RouteMatch, RouteMeta};

#[derive(Debug, Default)]
pub struct Router {
    routes: HashMap<Method, matchit::Router<(String, RouteMeta)>>,
    dispatch_unmatched: bool,
}

impl Router {
    pub fn dispatch_unmatched(&mut self) {
        self.dispatch_unmatched = true;
    }

    pub fn register(&mut self, method: Method, pattern: &str) -> Result<(), Error> {
        self.register_with_meta(method, pattern, RouteMeta::default())
    }

    pub fn register_with_meta(
        &mut self,
        method: Method,
        pattern: &str,
        meta: RouteMeta,
    ) -> Result<(), Error> {
        if !pattern.starts_with('/') || pattern.contains(['?', '#']) {
            return Err(Error::Route(pattern.into()));
        }
        self.routes
            .entry(method)
            .or_default()
            .insert(pattern, (pattern.to_owned(), meta))
            .map_err(|err| Error::Route(format!("{pattern}: {err}")))
    }

    pub fn resolve(&self, method: &Method, uri: &Uri) -> Option<RouteMatch> {
        let Some(found) = self.routes.get(method).and_then(|r| r.at(uri.path()).ok()) else {
            // Registered paths always start with '/', so an empty pattern identifies a miss.
            return self.dispatch_unmatched.then(|| RouteMatch {
                pattern: String::new(),
                params: HashMap::new(),
                meta: RouteMeta::default(),
            });
        };
        Some(RouteMatch {
            pattern: found.value.0.clone(),
            meta: found.value.1,
            params: found
                .params
                .iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_wins_in_both_orders_and_methods_are_independent() {
        for paths in [["/u/{id}", "/u/me"], ["/u/me", "/u/{id}"]] {
            let mut router = Router::default();
            for path in paths {
                router.register(Method::GET, path).unwrap();
            }
            router.register(Method::POST, "/u/{name}").unwrap();
            let uri = "/u/me?x=a%2Fb&x=2".parse().unwrap();
            assert_eq!(router.resolve(&Method::GET, &uri).unwrap().pattern, "/u/me");
            assert_eq!(
                router.resolve(&Method::POST, &uri).unwrap().params["name"],
                "me"
            );
            assert!(router.resolve(&Method::PUT, &uri).is_none());
            assert_eq!(uri.query(), Some("x=a%2Fb&x=2"));
        }
    }

    #[test]
    fn rejects_ambiguous_or_invalid_registrations() {
        let mut router = Router::default();
        router.register(Method::GET, "/{id}").unwrap();
        for path in ["/{id}", "/{name}", "bad", "/?x", "/{"] {
            assert!(router.register(Method::GET, path).is_err());
        }
    }
}
