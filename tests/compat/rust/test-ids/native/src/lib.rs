//! A Rust component whose test id follows its name: `Interactive::optional_test_id`
//! binds the id to a prop, and an empty name leaves the view without one.

use nsh_core::prelude::*;

#[native_module("app/native")]
fn native(registry: &mut Registry) {
    registry.register::<Named>();
}

/// The props of [`Named`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct NamedProps {
    /// The test id of the view; empty for none.
    pub name: Prop<SharedString>,
}

/// A view whose test id is its `name` prop, or none while the name is empty.
#[component]
pub fn Named(props: NamedProps) -> impl IntoElement {
    view().size_10().optional_test_id(move || {
        let name = props.name.get();
        (!name.is_empty()).then_some(name)
    })
}
