use std::fmt;

use nestjx_core::{HttpRequest, HttpResponse, RouteMeta};

#[derive(Debug)]
pub enum EdgeDecision {
    Continue,
    ShortCircuit(HttpResponse),
}

pub trait EdgeLayer: Send + Sync {
    fn on_request(&self, req: &mut HttpRequest, meta: &RouteMeta) -> EdgeDecision;

    fn on_response(&self, _req: &HttpRequest, _res: &mut HttpResponse, _meta: &RouteMeta) {}
}

#[derive(Default)]
pub struct EdgePipeline {
    layers: Vec<(&'static str, Box<dyn EdgeLayer>)>,
}

impl fmt::Debug for EdgePipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.layer_names()).finish()
    }
}

impl EdgePipeline {
    pub fn push(&mut self, name: &'static str, layer: impl EdgeLayer + 'static) {
        self.layers.push((name, Box::new(layer)));
    }

    pub fn layer_names(&self) -> impl Iterator<Item = &'static str> {
        self.layers.iter().map(|(name, _)| *name)
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Run in registration order, returning the first response and its metric label.
    pub fn on_request(
        &self,
        req: &mut HttpRequest,
        meta: &RouteMeta,
    ) -> Option<(&'static str, HttpResponse)> {
        for (name, layer) in &self.layers {
            if let EdgeDecision::ShortCircuit(response) = layer.on_request(req, meta) {
                return Some((name, response));
            }
        }
        None
    }

    /// Only dispatched responses unwind through the layers, in reverse order.
    pub fn on_response(&self, req: &HttpRequest, res: &mut HttpResponse, meta: &RouteMeta) {
        for (_, layer) in self.layers.iter().rev() {
            layer.on_response(req, res, meta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestjx_core::{RequestId, ResponseBody, RouteMatch};

    struct Trace(&'static str);

    impl EdgeLayer for Trace {
        fn on_request(&self, req: &mut HttpRequest, _: &RouteMeta) -> EdgeDecision {
            req.headers.append("trace", self.0.parse().unwrap());
            if self.0 == "stop" {
                return EdgeDecision::ShortCircuit(HttpResponse::new(ResponseBody::Buffered(
                    Default::default(),
                )));
            }
            EdgeDecision::Continue
        }

        fn on_response(&self, _: &HttpRequest, res: &mut HttpResponse, _: &RouteMeta) {
            res.headers_mut().append("trace", self.0.parse().unwrap());
        }
    }

    fn request() -> HttpRequest {
        HttpRequest {
            id: RequestId::Generated(1),
            version: Default::default(),
            method: Default::default(),
            uri: "/".parse().unwrap(),
            route: RouteMatch {
                pattern: "/".into(),
                params: Default::default(),
                meta: RouteMeta::default(),
            },
            headers: Default::default(),
            body: Default::default(),
        }
    }

    #[test]
    fn requests_run_in_order_and_responses_unwind() {
        let mut pipeline = EdgePipeline::default();
        let mut req = request();
        let meta = req.route.meta;
        assert!(pipeline.on_request(&mut req, &meta).is_none());
        pipeline.push("first", Trace("a"));
        pipeline.push("second", Trace("b"));
        assert!(pipeline.on_request(&mut req, &meta).is_none());
        assert!(req.headers.get_all("trace").iter().eq(["a", "b"]));
        let mut res = HttpResponse::new(ResponseBody::Buffered(Default::default()));
        pipeline.on_response(&req, &mut res, &meta);
        assert!(res.headers().get_all("trace").iter().eq(["b", "a"]));
    }

    #[test]
    fn first_short_circuit_stops_later_layers() {
        let mut pipeline = EdgePipeline::default();
        pipeline.push("first", Trace("a"));
        pipeline.push("block", Trace("stop"));
        pipeline.push("last", Trace("b"));
        let mut req = request();
        let meta = req.route.meta;
        let (name, _) = pipeline.on_request(&mut req, &meta).unwrap();
        assert_eq!(name, "block");
        assert!(req.headers.get_all("trace").iter().eq(["a", "stop"]));
    }
}
