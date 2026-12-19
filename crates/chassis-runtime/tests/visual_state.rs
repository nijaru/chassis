//! A visual control preset needs no audio schema, processor or device.
use chassis_runtime::{
    parameters::{ParameterDescriptor, ParameterValue},
    schema::{ComponentId, SemanticSchema, StateIdentity, StateSchemaVersion},
    semantics::{ComponentStateError, StateExportError, StateLoadError, StateValidationError},
    state::{StateDocument, StateEntry, StateLimits, StateMigration, StateValue},
};

struct AddInvert;
impl StateMigration for AddInvert {
    type Error = ComponentStateError;
    fn source_schema(&self) -> u32 {
        1
    }
    fn to_schema(&self) -> u32 {
        2
    }
    fn migrate(&self, document: StateDocument) -> Result<StateDocument, Self::Error> {
        assert_eq!(document.component_id(), "visual.tint");
        let mut next = StateDocument::new(document.component_id(), 2).unwrap();
        for entry in document.entries() {
            next.insert(entry.clone()).unwrap();
        }
        next.insert(StateEntry::parameter("invert", StateValue::Boolean(false)))
            .unwrap();
        Ok(next)
    }
}

fn schema(id: &str) -> SemanticSchema {
    SemanticSchema::new(
        Some(StateIdentity::new(
            ComponentId::new(id).unwrap(),
            StateSchemaVersion::new(2),
        )),
        vec![
            ParameterDescriptor::boolean("invert", "Invert", true).unwrap(),
            ParameterDescriptor::float("opacity", "Opacity", 0., 1., 1.).unwrap(),
        ],
    )
    .unwrap()
}

#[test]
fn visual_preset_migrates_then_round_trips_without_audio() {
    let limits = StateLimits::default();
    let mut old = StateDocument::new("visual.tint", 1).unwrap();
    old.insert(StateEntry::parameter("opacity", StateValue::Float(0.25)))
        .unwrap();
    let mask = StateEntry::new("mask", StateValue::Text("circle".into()));
    old.insert(mask.clone()).unwrap();
    let bytes = old.encode_with_limits(limits).unwrap();
    let check = |entries: &[StateEntry]| {
        if entries == std::slice::from_ref(&mask) {
            Ok(())
        } else {
            Err(ComponentStateError::UnsupportedCustomState)
        }
    };
    let tint = schema("visual.tint");
    let mut state = tint
        .decode_state(&bytes, limits, &[&AddInvert], check)
        .unwrap();
    assert_eq!(
        state.parameters().get("invert"),
        Some(&ParameterValue::Boolean(false))
    );
    assert!(state.set("opacity", ParameterValue::Float(2.)).is_err());
    assert_eq!(
        state.parameters().get("opacity"),
        Some(&ParameterValue::Float(0.25))
    );
    state.set("opacity", ParameterValue::Float(0.75)).unwrap();
    let current = state.state_document().unwrap();
    assert_eq!(current.schema_version(), 2);
    let loaded = tint.admit_state(&current, check).unwrap();
    assert_eq!(loaded.custom(), std::slice::from_ref(&mask));
    assert_eq!(loaded.state_document().unwrap(), current);
    assert!(matches!(
        tint.admit_state(&current, |_| Err(
            ComponentStateError::UnsupportedCustomState
        )),
        Err(StateValidationError::Product(_))
    ));
    assert!(matches!(
        schema("visual.blur").decode_state(&bytes, limits, &[&AddInvert], |_| panic!()),
        Err(StateLoadError::Validation(
            StateValidationError::ComponentIdentityMismatch { .. }
        ))
    ));
}

#[test]
fn transient_defaults_cannot_acquire_a_persistence_identity() {
    let schema = SemanticSchema::new(None, vec![]).unwrap();
    let state = schema.defaults(vec![], |_| Ok(())).unwrap();
    assert!(matches!(
        state.state_document(),
        Err(StateExportError::MissingStateIdentity)
    ));
}
