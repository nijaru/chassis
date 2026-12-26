//! Public control policy: numeric bounds, author mapping/text, and schema identity.

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    parameters::{
        ChoiceOption, FloatMapping, FloatSpec, ParameterControlError, ParameterControlPolicy,
        ParameterDescriptor, ParameterKind, ParameterLimits, ParameterStore, ParameterStoreError,
        ParameterValue,
    },
    process::{ActivationConfig, ProcessConfig},
    runtime::{BoundComponent, Component, Processor},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
};
use core::{convert::Infallible, fmt, num::NonZeroU32};

#[path = "../../../examples/clap-conformance/dsp/src/trim_control.rs"]
mod trim_control;
use trim_control::{TrimControl, TrimMapping};

fn trim(precision: u8) -> ParameterDescriptor {
    ParameterDescriptor::float("trim", "Trim", 0.0, 1.0, 0.5)
        .unwrap()
        .with_control_policy(TrimControl { precision })
        .unwrap()
        .with_float_mapping(TrimMapping)
        .unwrap()
}

#[test]
fn static_float_resolves_per_schema_and_recalls_by_key() {
    use chassis_runtime::schema::{SemanticSchema, StateIdentity};
    const TRIM: FloatSpec = FloatSpec::new("trim", "Trim", 0., 1., 0.5);
    let identity = || {
        Some(StateIdentity::new(
            ComponentId::new("test.trim").unwrap(),
            StateSchemaVersion::new(1),
        ))
    };
    let other = ParameterDescriptor::float("other", "Other", 0., 1., 0.).unwrap();
    let schema =
        SemanticSchema::new(identity(), vec![TRIM.descriptor().unwrap(), other.clone()]).unwrap();
    let mut first = schema.defaults(vec![], |_| Ok(())).unwrap();
    let second = schema.defaults(vec![], |_| Ok(())).unwrap();
    let trim = TRIM.resolve(first.parameters()).unwrap();
    first.set(TRIM.key(), ParameterValue::Float(0.75)).unwrap();
    assert_eq!(trim.value(first.parameters()), Ok(0.75));
    assert_eq!(trim.value(second.parameters()), Ok(0.5));

    // A dynamically supplied label and a different declaration order do not
    // change persistent identity. Reusing the old dense handle would read "other".
    let renamed =
        ParameterDescriptor::float(TRIM.key(), String::from("Level"), 0., 1., 0.5).unwrap();
    let reordered = SemanticSchema::new(identity(), vec![other, renamed]).unwrap();
    let loaded = reordered
        .admit_state(&first.state_document().unwrap(), |_| Ok(()))
        .unwrap();
    let rebound = TRIM.resolve(loaded.parameters()).unwrap();
    assert_ne!(trim.index(), rebound.index());
    assert_eq!(rebound.value(loaded.parameters()), Ok(0.75));
}

#[test]
fn static_float_reports_definition_and_lookup_errors_at_setup() {
    use chassis_runtime::parameters::ParameterType;
    const TRIM: FloatSpec = FloatSpec::new("trim", "Trim", 0., 1., 0.5);
    let missing = ParameterStore::new(&[]).unwrap();
    assert_eq!(
        TRIM.resolve(&missing),
        Err(ParameterStoreError::UnknownParameter("trim".into()))
    );
    let wrong =
        ParameterStore::new(&[ParameterDescriptor::boolean("trim", "Trim", false).unwrap()])
            .unwrap();
    assert_eq!(
        TRIM.resolve(&wrong),
        Err(ParameterStoreError::WrongParameterType {
            parameter: "trim".into(),
            expected: ParameterType::Float,
            actual: ParameterType::Boolean,
        })
    );
    let invalid = FloatSpec::new("trim", "Trim", 0., 1., 2.);
    assert!(matches!(
        ComponentSchemaError::from(invalid.descriptor().unwrap_err()),
        ComponentSchemaError::Parameters(ParameterStoreError::InvalidDefinition(_))
    ));
}

#[test]
fn standalone_store_enforces_both_admission_limits() {
    let mode = ParameterDescriptor::choice(
        "mode",
        "Mode",
        vec![
            ChoiceOption::new("a", "A").unwrap(),
            ChoiceOption::new("b", "B").unwrap(),
        ],
        "a",
    )
    .unwrap();
    let descriptors = [trim(1), mode];
    let mut limits = ParameterLimits {
        max_parameters: 1,
        max_choices_per_parameter: 1,
    };
    assert!(matches!(
        ParameterStore::new_with_limits(&descriptors, limits),
        Err(ParameterStoreError::SchemaTooLarge {
            actual: 2,
            maximum: 1
        })
    ));
    limits.max_parameters = 2;
    assert!(matches!(
        ParameterStore::new_with_limits(&descriptors, limits),
        Err(ParameterStoreError::ChoicesTooLarge {
            actual: 2,
            maximum: 1,
            ..
        })
    ));
    limits.max_choices_per_parameter = 2;
    ParameterStore::new_with_limits(&descriptors, limits).unwrap();
}

#[test]
fn prepared_mapping_and_text_policy_preserve_plain_state() {
    let descriptor = trim(1);
    for (normalized, plain) in [(0.0, 0.0), (0.5, 0.25), (1.0, 1.0)] {
        let value = ParameterValue::Float(plain);
        assert_eq!(descriptor.normalized_to_value(normalized).unwrap(), value);
        assert_eq!(
            descriptor.value_to_normalized(&value).unwrap().to_bits(),
            normalized.to_bits()
        );
    }
    let mut text = String::new();
    descriptor
        .format_value(&ParameterValue::Float(0.12345), &mut text)
        .unwrap();
    assert_eq!(text, "12.3 %");
    let ParameterValue::Float(parsed) = descriptor.parse_value(&text).unwrap() else {
        panic!("float policy");
    };
    // Decimal percent parsing introduces binary rounding, independently of
    // the deliberately coarser one-decimal display quantization.
    assert!((parsed - 0.123).abs() <= f64::EPSILON * 0.123);
    for text in ["12.3", "101 %", "-1 %", "NaN %"] {
        assert!(descriptor.parse_value(text).is_err());
    }
    assert!(
        ParameterDescriptor::float("wrong", "Wrong", 1.0, 2.0, 1.0)
            .unwrap()
            .with_control_policy(TrimControl { precision: 1 })
            .is_err()
    );
    let component = BoundComponent::new(Definition(1)).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .parameters_mut()
        .set("trim", ParameterValue::Float(0.25))
        .unwrap();
    let document = runtime.state_document().unwrap();
    assert!(
        document
            .entries()
            .iter()
            .any(|entry| entry.key() == "parameter/trim"
                && entry.value() == &chassis_runtime::state::StateValue::Float(0.25))
    );
}

#[test]
fn standard_mapping_handles_extreme_float_domains_and_exact_endpoints() {
    for (minimum, maximum) in [
        (-f64::MAX, f64::MAX),
        (f64::MAX / 2.0, f64::MAX),
        (f64::from_bits(1), f64::from_bits(2)),
        (-f64::from_bits(2), f64::from_bits(1)),
        (7.0, 7.0),
    ] {
        let descriptor = ParameterDescriptor::float("x", "X", minimum, maximum, minimum).unwrap();
        assert_eq!(
            descriptor.normalized_to_value(0.0).unwrap(),
            ParameterValue::Float(minimum)
        );
        assert_eq!(
            descriptor.normalized_to_value(1.0).unwrap(),
            ParameterValue::Float(maximum)
        );
        assert_eq!(
            descriptor
                .value_to_normalized(&ParameterValue::Float(minimum))
                .unwrap()
                .to_bits(),
            0.0_f64.to_bits()
        );
        assert_eq!(
            descriptor.normalized_to_value(0.5).unwrap(),
            ParameterValue::Float(minimum.midpoint(maximum))
        );
        for normalized in [0.01, 0.25, 0.75, 0.99] {
            let value = descriptor.normalized_to_value(normalized).unwrap();
            descriptor.validate_value(&value).unwrap();
        }
    }
}

#[test]
fn standard_discrete_mapping_and_text_use_their_declared_rounding() {
    let integer = ParameterDescriptor::integer("i", "I", -4, 4, 0).unwrap();
    assert_eq!(
        integer.normalized_to_value(0.5625).unwrap(),
        ParameterValue::Integer(1)
    );
    assert_eq!(
        integer.parse_value("-2.7").unwrap(),
        ParameterValue::Integer(-2)
    );
    assert!(integer.parse_value("-4.1").is_err());
    let boolean = ParameterDescriptor::boolean("b", "B", false).unwrap();
    assert_eq!(
        boolean.normalized_to_value(0.5).unwrap(),
        ParameterValue::Boolean(true)
    );
    assert_eq!(
        boolean.parse_value("0.99").unwrap(),
        ParameterValue::Boolean(false)
    );
    let choice = ParameterDescriptor::choice(
        "c",
        "C",
        vec![
            ChoiceOption::new("first-id", "First").unwrap(),
            ChoiceOption::new("last-id", "Last").unwrap(),
        ],
        "first-id",
    )
    .unwrap();
    assert_eq!(
        choice.normalized_to_value(0.5).unwrap(),
        choice.parse_value("Last").unwrap()
    );
    let value = choice.parse_value(" First ").unwrap();
    assert_eq!(
        choice
            .value_from_event(choice.event_from_value(&value).unwrap())
            .unwrap(),
        value
    );
    let wide = ParameterDescriptor::integer("wide", "Wide", i64::MIN, i64::MAX, 0).unwrap();
    for value in [i64::MIN, i64::MAX - 1, i64::MAX] {
        let mut text = String::new();
        wide.format_value(&ParameterValue::Integer(value), &mut text)
            .unwrap();
        assert_eq!(
            wide.parse_value(&text).unwrap(),
            ParameterValue::Integer(value)
        );
    }
    for text in [
        "9223372036854775808",
        "-9223372036854775809",
        "-9223372036854775809.0",
    ] {
        assert!(wide.parse_value(text).is_err());
    }
    assert_eq!(
        wide.normalized_to_value(0.0).unwrap(),
        ParameterValue::Integer(i64::MIN)
    );
    assert_eq!(
        wide.normalized_to_value(1.0).unwrap(),
        ParameterValue::Integer(i64::MAX)
    );
    let constant =
        ParameterDescriptor::integer("fixed", "Fixed", i64::MAX, i64::MAX, i64::MAX).unwrap();
    assert_eq!(
        constant.normalized_to_value(0.25).unwrap(),
        ParameterValue::Integer(i64::MAX)
    );
}

#[derive(Debug, PartialEq)]
struct BadInterior;
impl FloatMapping for BadInterior {
    fn validate(&self, _: f64, _: f64) -> Result<(), ParameterControlError> {
        Ok(())
    }
    fn plain_to_normalized(&self, value: f64) -> Result<f64, ParameterControlError> {
        Ok(if value.to_bits() == 0.25_f64.to_bits() {
            f64::NAN
        } else {
            value
        })
    }
    fn normalized_to_plain(&self, value: f64) -> f64 {
        if value.to_bits() == 0.25_f64.to_bits() {
            f64::NAN
        } else {
            value
        }
    }
}
impl ParameterControlPolicy for BadInterior {
    fn parse(&self, _: &ParameterKind, _: &str) -> Result<ParameterValue, ParameterControlError> {
        Ok(ParameterValue::Float(2.0))
    }
    fn format(
        &self,
        _: &ParameterKind,
        _: &ParameterValue,
        writer: &mut dyn fmt::Write,
    ) -> fmt::Result {
        let _ = writer.write_str("ignored error");
        Ok(())
    }
}
struct RejectWriter;
impl fmt::Write for RejectWriter {
    fn write_str(&mut self, _: &str) -> fmt::Result {
        Err(fmt::Error)
    }
}

#[test]
fn wide_integer_mapping_preserves_exact_binary_rounding() {
    let below_half_step = 2.0_f64.powi(-65);
    for (minimum, maximum, position, expected) in [
        (0, (1_i64 << 53) + 1, 0.5, (1_i64 << 52) + 1),
        (0, (1_i64 << 54) + 2, 0.25, (1_i64 << 52) + 1),
        (i64::MIN, i64::MAX - 1, 0.5, -1),
        (i64::MIN, i64::MAX, 0.5, 0),
        // (2^64 - 1) * 2^-65 is just below half a step; the
        // adjacent binary coordinate is above it, not another tie.
        (i64::MIN, i64::MAX, below_half_step, i64::MIN),
        (
            i64::MIN,
            i64::MAX,
            f64::from_bits(below_half_step.to_bits() + 1),
            i64::MIN + 1,
        ),
    ] {
        let descriptor =
            ParameterDescriptor::integer("wide", "Wide", minimum, maximum, minimum).unwrap();
        assert_eq!(
            descriptor.normalized_to_value(position).unwrap(),
            ParameterValue::Integer(expected)
        );
    }
}

#[test]
fn mapping_outputs_and_writer_failures_are_checked_after_admission() {
    let descriptor = ParameterDescriptor::float("x", "X", 0.0, 1.0, 0.5)
        .unwrap()
        .with_control_policy(BadInterior)
        .unwrap()
        .with_float_mapping(BadInterior)
        .unwrap();
    for normalized in [f64::NAN, f64::INFINITY, -0.1, 1.1, 0.25] {
        assert!(descriptor.normalized_to_value(normalized).is_err());
    }
    assert!(
        descriptor
            .value_to_normalized(&ParameterValue::Float(0.25))
            .is_err()
    );
    assert!(
        descriptor
            .value_to_normalized(&ParameterValue::Boolean(true))
            .is_err()
    );
    assert!(descriptor.parse_value("anything").is_err());
    assert_eq!(
        descriptor.format_value(&ParameterValue::Float(0.5), &mut RejectWriter),
        Err(ParameterControlError::Formatting)
    );
}

struct Definition(u8);
struct Dsp;
impl Processor for Dsp {}
impl Component for Definition {
    type Processor = Dsp;
    type ActivationError = Infallible;
    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.controls").unwrap(),
            StateSchemaVersion::new(1),
            vec![trim(self.0)],
        )
    }
    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<Dsp, Infallible> {
        Ok(Dsp)
    }
}

#[test]
fn runtime_requires_original_binding_for_reactivation() {
    let config = ProcessConfig::new(
        48_000.0,
        NonZeroU32::new(1),
        NonZeroU32::new(64).unwrap(),
        0,
    )
    .unwrap();
    let component = BoundComponent::new(Definition(1)).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    runtime.deactivate().unwrap();
    let foreign = BoundComponent::new(Definition(2)).unwrap();
    assert!(
        runtime
            .activate(&foreign, config, DEFAULT_EFFECT_CONFIGURATION)
            .is_err()
    );
}
