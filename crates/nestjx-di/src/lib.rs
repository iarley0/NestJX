use std::{
    any::{Any, TypeId, type_name},
    collections::{HashMap, HashSet},
    fmt,
    sync::Arc,
};

use thiserror::Error;

/// Describes a dependency edge from a consumer provider to a required provider type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dependency {
    pub type_id: TypeId,
    pub type_name: &'static str,
}

impl Dependency {
    /// Creates a dependency descriptor for type `T`.
    #[must_use]
    pub fn of<T: 'static>() -> Self {
        Self {
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
        }
    }
}

/// Errors produced while building or resolving from a dependency injection container.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiError {
    #[error("duplicate provider registered: {0}")]
    DuplicateProvider(&'static str),
    #[error("missing dependency '{dependency}' required by '{consumer}'")]
    MissingDependency {
        consumer: &'static str,
        dependency: &'static str,
    },
    #[error("dependency cycle detected: {}", .0.join(" -> "))]
    Cycle(Vec<&'static str>),
    #[error("provider not registered in container: {0}")]
    NotRegistered(&'static str),
    #[error("provider type mismatch for: {0}")]
    TypeMismatch(&'static str),
    #[error("failed to initialize provider '{provider}': {message}")]
    InitFailed {
        provider: &'static str,
        message: String,
    },
}

/// A singleton service or controller constructible by [`AppContainer`].
pub trait Injectable: Send + Sync + Sized + 'static {
    /// Human-readable type name used in diagnostics and cycle traces.
    #[must_use]
    fn type_name() -> &'static str {
        type_name::<Self>()
    }

    /// Declares all dependency types required before constructing `Self`.
    #[must_use]
    fn dependencies() -> Vec<Dependency> {
        Vec::new()
    }

    /// Constructs `Self` once all declared dependencies have been initialized.
    fn build(container: &AppContainer) -> Result<Self, DiError>;
}

/// Marker alias matching NestJS provider terminology.
pub trait Provider: Injectable {}

impl<T: Injectable> Provider for T {}

/// Groups related imports, providers, and controllers for container registration.
pub trait Module: 'static {
    fn register(builder: &mut ContainerBuilder);
}

type ProviderFactory =
    Box<dyn FnOnce(&AppContainer) -> Result<Arc<dyn Any + Send + Sync>, DiError> + Send + Sync>;

struct ProviderRegistration {
    type_name: &'static str,
    dependencies: Vec<Dependency>,
    factory: ProviderFactory,
}

enum Entry {
    Provider(ProviderRegistration),
    Instance {
        type_name: &'static str,
        value: Arc<dyn Any + Send + Sync>,
    },
}

impl Entry {
    fn type_name(&self) -> &'static str {
        match self {
            Self::Provider(reg) => reg.type_name,
            Self::Instance { type_name, .. } => type_name,
        }
    }
}

/// Collects modules, providers, pre-built instances, and typed extensions before
/// validating and topologically booting an [`AppContainer`].
#[derive(Default)]
pub struct ContainerBuilder {
    entries: HashMap<TypeId, Entry>,
    registration_order: Vec<TypeId>,
    visited_modules: HashSet<TypeId>,
    extensions: Vec<Box<dyn Any + Send + Sync>>,
    duplicate_error: Option<&'static str>,
}

impl fmt::Debug for ContainerBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let registered: Vec<&'static str> = self
            .registration_order
            .iter()
            .filter_map(|id| self.entries.get(id).map(Entry::type_name))
            .collect();
        f.debug_struct("ContainerBuilder")
            .field("registered", &registered)
            .field("visited_modules", &self.visited_modules.len())
            .field("extensions", &self.extensions.len())
            .field("duplicate_error", &self.duplicate_error)
            .finish()
    }
}

impl ContainerBuilder {
    /// Creates an empty container builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a [`Module`] idempotently (deduplicated by `TypeId`).
    pub fn register_module<M: Module>(&mut self) -> &mut Self {
        let id = TypeId::of::<M>();
        if self.visited_modules.insert(id) {
            M::register(self);
        }
        self
    }

    /// Registers an [`Injectable`] provider type to be constructed once at boot.
    ///
    /// Registering the same type twice records [`DiError::DuplicateProvider`] and
    /// causes [`Self::build`] to fail.
    pub fn register_provider<T: Injectable>(&mut self) -> &mut Self {
        let id = TypeId::of::<T>();
        if self.entries.contains_key(&id) {
            self.duplicate_error.get_or_insert(T::type_name());
            return self;
        }
        let reg = ProviderRegistration {
            type_name: T::type_name(),
            dependencies: T::dependencies(),
            factory: Box::new(|container| {
                let built = T::build(container)?;
                Ok(Arc::new(built))
            }),
        };
        self.entries.insert(id, Entry::Provider(reg));
        self.registration_order.push(id);
        self
    }

    /// Registers a pre-built singleton instance.
    ///
    /// Registering the same type twice records [`DiError::DuplicateProvider`] and
    /// causes [`Self::build`] to fail. Use [`Self::override_instance`] for testing overrides.
    pub fn register_instance<T: Send + Sync + 'static>(&mut self, instance: Arc<T>) -> &mut Self {
        let id = TypeId::of::<T>();
        if self.entries.contains_key(&id) {
            self.duplicate_error.get_or_insert(type_name::<T>());
            return self;
        }
        self.entries.insert(
            id,
            Entry::Instance {
                type_name: type_name::<T>(),
                value: instance,
            },
        );
        self.registration_order.push(id);
        self
    }

    /// Inserts or replaces a singleton instance for type `T` (useful for test doubles).
    pub fn override_instance<T: Send + Sync + 'static>(&mut self, instance: Arc<T>) -> &mut Self {
        let id = TypeId::of::<T>();
        if !self.entries.contains_key(&id) {
            self.registration_order.push(id);
        }
        self.entries.insert(
            id,
            Entry::Instance {
                type_name: type_name::<T>(),
                value: instance,
            },
        );
        self
    }

    /// Attaches an opaque typed extension (such as controller route metadata) to the container.
    pub fn register_extension<E: Send + Sync + 'static>(&mut self, extension: E) -> &mut Self {
        self.extensions.push(Box::new(extension));
        self
    }

    /// Validates all provider dependencies, checks for cycles, and constructs all
    /// singletons once in deterministic topological order.
    pub fn build(mut self) -> Result<AppContainer, DiError> {
        if let Some(duplicate) = self.duplicate_error {
            return Err(DiError::DuplicateProvider(duplicate));
        }

        // Validate that every declared dependency is registered before running DFS.
        for &id in &self.registration_order {
            if let Some(Entry::Provider(reg)) = self.entries.get(&id) {
                for dep in &reg.dependencies {
                    if !self.entries.contains_key(&dep.type_id) {
                        return Err(DiError::MissingDependency {
                            consumer: reg.type_name,
                            dependency: dep.type_name,
                        });
                    }
                }
            }
        }

        let topo_order = topological_sort(&self.registration_order, &self.entries)?;

        let mut singletons: HashMap<TypeId, Arc<dyn Any + Send + Sync>> =
            HashMap::with_capacity(self.entries.len());
        let mut resolution_order = Vec::with_capacity(topo_order.len());

        // Seed pre-built instances first.
        for &id in &topo_order {
            if matches!(self.entries.get(&id), Some(Entry::Instance { .. }))
                && let Some(Entry::Instance { type_name, value }) = self.entries.remove(&id)
            {
                singletons.insert(id, value);
                resolution_order.push(type_name);
            }
        }

        let mut container = AppContainer {
            singletons: Arc::new(singletons),
            resolution_order: Arc::new(Vec::new()),
            extensions: Arc::new(Vec::new()),
        };

        // Construct provider singletons in deterministic topological order.
        for id in topo_order {
            if let Some(Entry::Provider(reg)) = self.entries.remove(&id) {
                let built = (reg.factory)(&container)?;
                let map = Arc::make_mut(&mut container.singletons);
                map.insert(id, built);
                resolution_order.push(reg.type_name);
            }
        }

        container.resolution_order = Arc::new(resolution_order);
        container.extensions = Arc::new(self.extensions);
        Ok(container)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Visited,
}

fn topological_sort(
    registration_order: &[TypeId],
    entries: &HashMap<TypeId, Entry>,
) -> Result<Vec<TypeId>, DiError> {
    let mut state: HashMap<TypeId, VisitState> = HashMap::with_capacity(registration_order.len());
    let mut stack: Vec<(TypeId, &'static str)> = Vec::new();
    let mut order: Vec<TypeId> = Vec::with_capacity(registration_order.len());

    for &root in registration_order {
        if !state.contains_key(&root) {
            visit(root, entries, &mut state, &mut stack, &mut order)?;
        }
    }

    Ok(order)
}

fn visit(
    id: TypeId,
    entries: &HashMap<TypeId, Entry>,
    state: &mut HashMap<TypeId, VisitState>,
    stack: &mut Vec<(TypeId, &'static str)>,
    order: &mut Vec<TypeId>,
) -> Result<(), DiError> {
    let Some(entry) = entries.get(&id) else {
        return Ok(());
    };
    let name = entry.type_name();
    state.insert(id, VisitState::Visiting);
    stack.push((id, name));

    if let Entry::Provider(reg) = entry {
        for dep in &reg.dependencies {
            match state.get(&dep.type_id).copied() {
                Some(VisitState::Visiting) => {
                    let start = stack
                        .iter()
                        .position(|(seen_id, _)| *seen_id == dep.type_id)
                        .unwrap_or(0);
                    let mut cycle: Vec<&'static str> = stack[start..]
                        .iter()
                        .map(|(_, seen_name)| *seen_name)
                        .collect();
                    cycle.push(dep.type_name);
                    return Err(DiError::Cycle(cycle));
                }
                Some(VisitState::Visited) => {}
                None => visit(dep.type_id, entries, state, stack, order)?,
            }
        }
    }

    stack.pop();
    state.insert(id, VisitState::Visited);
    order.push(id);
    Ok(())
}

/// Immutable, lock-free runtime dependency injection container.
#[derive(Clone)]
pub struct AppContainer {
    singletons: Arc<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    resolution_order: Arc<Vec<&'static str>>,
    extensions: Arc<Vec<Box<dyn Any + Send + Sync>>>,
}

impl fmt::Debug for AppContainer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppContainer")
            .field("providers", &self.resolution_order)
            .field("extensions", &self.extensions.len())
            .finish()
    }
}

impl AppContainer {
    /// Builds a container starting from a root [`Module`].
    pub fn from_module<M: Module>() -> Result<Self, DiError> {
        let mut builder = ContainerBuilder::new();
        builder.register_module::<M>();
        builder.build()
    }

    /// Resolves a registered singleton by type in O(1) with zero locks.
    pub fn resolve<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, DiError> {
        let Some(entry) = self.singletons.get(&TypeId::of::<T>()) else {
            return Err(DiError::NotRegistered(type_name::<T>()));
        };
        Arc::clone(entry)
            .downcast::<T>()
            .map_err(|_| DiError::TypeMismatch(type_name::<T>()))
    }

    /// Returns the deterministic boot order in which providers were initialized.
    #[must_use]
    pub fn resolution_order(&self) -> &[&'static str] {
        &self.resolution_order
    }

    /// Iterates over all registered extensions of type `E`.
    pub fn extensions<E: Send + Sync + 'static>(&self) -> impl Iterator<Item = &E> {
        self.extensions
            .iter()
            .filter_map(|ext| ext.downcast_ref::<E>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct Config {
        prefix: String,
    }

    impl Injectable for Config {
        fn build(_container: &AppContainer) -> Result<Self, DiError> {
            Ok(Self {
                prefix: "hello".to_owned(),
            })
        }
    }

    #[derive(Debug)]
    struct Greeter {
        config: Arc<Config>,
        calls: AtomicUsize,
    }

    impl Injectable for Greeter {
        fn dependencies() -> Vec<Dependency> {
            vec![Dependency::of::<Config>()]
        }

        fn build(container: &AppContainer) -> Result<Self, DiError> {
            Ok(Self {
                config: container.resolve::<Config>()?,
                calls: AtomicUsize::new(0),
            })
        }
    }

    #[derive(Debug)]
    struct AppService {
        greeter: Arc<Greeter>,
    }

    impl Injectable for AppService {
        fn dependencies() -> Vec<Dependency> {
            vec![Dependency::of::<Greeter>()]
        }

        fn build(container: &AppContainer) -> Result<Self, DiError> {
            Ok(Self {
                greeter: container.resolve::<Greeter>()?,
            })
        }
    }

    #[test]
    fn topological_resolution_is_deterministic_and_singleton() {
        let mut builder = ContainerBuilder::new();
        // Register out of dependency order intentionally.
        builder
            .register_provider::<AppService>()
            .register_provider::<Greeter>()
            .register_provider::<Config>();

        let container = builder.build().unwrap();
        assert_eq!(
            container.resolution_order(),
            &[
                Config::type_name(),
                Greeter::type_name(),
                AppService::type_name()
            ]
        );

        let app = container.resolve::<AppService>().unwrap();
        let greeter = container.resolve::<Greeter>().unwrap();
        assert_eq!(app.greeter.config.prefix, "hello");
        greeter.calls.fetch_add(1, Ordering::Relaxed);
        assert_eq!(app.greeter.calls.load(Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(&app.greeter, &greeter));
    }

    #[test]
    fn rejects_duplicate_providers() {
        let mut builder = ContainerBuilder::new();
        builder
            .register_provider::<Config>()
            .register_provider::<Config>();
        let err = builder.build().unwrap_err();
        assert_eq!(err, DiError::DuplicateProvider(Config::type_name()));
    }

    #[test]
    fn reports_missing_dependency_clearly() {
        let mut builder = ContainerBuilder::new();
        builder.register_provider::<Greeter>();
        let err = builder.build().unwrap_err();
        assert_eq!(
            err,
            DiError::MissingDependency {
                consumer: Greeter::type_name(),
                dependency: Config::type_name(),
            }
        );
    }

    #[test]
    fn detects_dependency_cycles() {
        #[derive(Debug)]
        struct A;
        #[derive(Debug)]
        struct B;
        #[derive(Debug)]
        struct C;

        impl Injectable for A {
            fn dependencies() -> Vec<Dependency> {
                vec![Dependency::of::<B>()]
            }
            fn build(_: &AppContainer) -> Result<Self, DiError> {
                Ok(Self)
            }
        }
        impl Injectable for B {
            fn dependencies() -> Vec<Dependency> {
                vec![Dependency::of::<C>()]
            }
            fn build(_: &AppContainer) -> Result<Self, DiError> {
                Ok(Self)
            }
        }
        impl Injectable for C {
            fn dependencies() -> Vec<Dependency> {
                vec![Dependency::of::<A>()]
            }
            fn build(_: &AppContainer) -> Result<Self, DiError> {
                Ok(Self)
            }
        }

        let mut builder = ContainerBuilder::new();
        builder
            .register_provider::<A>()
            .register_provider::<B>()
            .register_provider::<C>();
        let err = builder.build().unwrap_err();
        assert_eq!(
            err,
            DiError::Cycle(vec![
                A::type_name(),
                B::type_name(),
                C::type_name(),
                A::type_name(),
            ])
        );
    }

    #[test]
    fn diamond_module_imports_are_idempotent_and_override_works() {
        struct SharedModule;
        impl Module for SharedModule {
            fn register(builder: &mut ContainerBuilder) {
                builder.register_provider::<Config>();
            }
        }
        struct LeftModule;
        impl Module for LeftModule {
            fn register(builder: &mut ContainerBuilder) {
                builder.register_module::<SharedModule>();
                builder.register_provider::<Greeter>();
            }
        }
        struct RightModule;
        impl Module for RightModule {
            fn register(builder: &mut ContainerBuilder) {
                builder.register_module::<SharedModule>();
                builder.register_provider::<AppService>();
            }
        }
        struct RootModule;
        impl Module for RootModule {
            fn register(builder: &mut ContainerBuilder) {
                builder
                    .register_module::<LeftModule>()
                    .register_module::<RightModule>();
            }
        }

        let container = AppContainer::from_module::<RootModule>().unwrap();
        assert_eq!(
            container
                .resolve::<AppService>()
                .unwrap()
                .greeter
                .config
                .prefix,
            "hello"
        );

        let mut builder = ContainerBuilder::new();
        builder
            .register_module::<RootModule>()
            .override_instance(Arc::new(Config {
                prefix: "override".to_owned(),
            }));
        let overridden = builder.build().unwrap();
        assert_eq!(
            overridden
                .resolve::<AppService>()
                .unwrap()
                .greeter
                .config
                .prefix,
            "override"
        );
    }

    #[test]
    fn detects_self_cycle_and_handles_not_registered_and_init_error() {
        #[derive(Debug)]
        struct SelfDep;

        impl Injectable for SelfDep {
            fn dependencies() -> Vec<Dependency> {
                vec![Dependency::of::<SelfDep>()]
            }
            fn build(_: &AppContainer) -> Result<Self, DiError> {
                Ok(Self)
            }
        }

        let mut builder = ContainerBuilder::new();
        builder.register_provider::<SelfDep>();
        assert_eq!(
            builder.build().unwrap_err(),
            DiError::Cycle(vec![SelfDep::type_name(), SelfDep::type_name()])
        );

        #[derive(Debug)]
        struct Broken;

        impl Injectable for Broken {
            fn build(_: &AppContainer) -> Result<Self, DiError> {
                Err(DiError::InitFailed {
                    provider: Self::type_name(),
                    message: "boom".to_owned(),
                })
            }
        }

        let mut builder = ContainerBuilder::new();
        builder.register_provider::<Broken>();
        assert_eq!(
            builder.build().unwrap_err(),
            DiError::InitFailed {
                provider: Broken::type_name(),
                message: "boom".to_owned(),
            }
        );

        let container = ContainerBuilder::new().build().unwrap();
        assert_eq!(
            container.resolve::<Config>().unwrap_err(),
            DiError::NotRegistered(Config::type_name())
        );

        let mut dup_builder = ContainerBuilder::new();
        dup_builder
            .register_provider::<Config>()
            .register_instance(Arc::new(Config {
                prefix: "dup".to_owned(),
            }));
        assert_eq!(
            dup_builder.build().unwrap_err(),
            DiError::DuplicateProvider(Config::type_name())
        );
    }
}
