//! Setup-resolved typed parameter access. Handles belong to the schema that resolved them.

use super::{
    ChoiceIndex, ParameterDescriptor, ParameterEventValueError, ParameterIndex, ParameterKind,
    ParameterStore, ParameterStoreError, ParameterType, ParameterValueError,
};
use crate::{
    automation::{
        BooleanParameterCursor, ChoiceParameterCursor, FloatParameterCursor,
        IntegerParameterCursor, ParameterCursorError, ParameterEventValue,
    },
    modulation::{GlobalFloatModulation, ModulatedFloatCursor},
    process::ProcessBlock,
};

/// A schema-local floating-point parameter resolved during setup.
///
/// Like dense indices, handles must only be used with the schema that resolved
/// them. Access detects unknown indices and wrong types, not another schema's
/// coincidentally matching index and type. The domain and modulation capability
/// are cached here during setup. Cursors borrow the consumed store's prepared
/// mapper by dense index, without stable lookup or owning handle clone/drop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatParameter {
    index: ParameterIndex,
    domain: GlobalFloatModulation,
    modulated: bool,
}

/// A schema-local integer parameter resolved during setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegerParameter(ParameterIndex);

/// A schema-local Boolean parameter resolved during setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BooleanParameter(ParameterIndex);

/// A schema-local choice parameter resolved during setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceParameter(ParameterIndex);

impl ParameterStore {
    /// Resolve a floating-point parameter and check its type off the audio thread.
    ///
    /// # Errors
    /// Returns an unknown-key or wrong-type error.
    pub fn float_parameter(
        &self,
        key: impl AsRef<str>,
    ) -> Result<FloatParameter, ParameterStoreError> {
        let (index, descriptor) = self.typed_parameter(key.as_ref(), ParameterType::Float)?;
        let ParameterKind::Float {
            minimum, maximum, ..
        } = *descriptor.kind()
        else {
            unreachable!("typed_parameter checked the float type");
        };
        Ok(FloatParameter {
            index,
            domain: GlobalFloatModulation::new(minimum, maximum),
            modulated: descriptor.global_modulation().is_some(),
        })
    }

    /// Resolve an integer parameter and check its type off the audio thread.
    ///
    /// # Errors
    /// Returns an unknown-key or wrong-type error.
    pub fn integer_parameter(
        &self,
        key: impl AsRef<str>,
    ) -> Result<IntegerParameter, ParameterStoreError> {
        self.typed_parameter(key.as_ref(), ParameterType::Integer)
            .map(|(index, _)| IntegerParameter(index))
    }

    /// Resolve a Boolean parameter and check its type off the audio thread.
    ///
    /// # Errors
    /// Returns an unknown-key or wrong-type error.
    pub fn boolean_parameter(
        &self,
        key: impl AsRef<str>,
    ) -> Result<BooleanParameter, ParameterStoreError> {
        self.typed_parameter(key.as_ref(), ParameterType::Boolean)
            .map(|(index, _)| BooleanParameter(index))
    }

    /// Resolve a choice parameter and check its type off the audio thread.
    ///
    /// # Errors
    /// Returns an unknown-key or wrong-type error.
    pub fn choice_parameter(
        &self,
        key: impl AsRef<str>,
    ) -> Result<ChoiceParameter, ParameterStoreError> {
        self.typed_parameter(key.as_ref(), ParameterType::Choice)
            .map(|(index, _)| ChoiceParameter(index))
    }

    fn typed_parameter(
        &self,
        key: &str,
        expected: ParameterType,
    ) -> Result<(ParameterIndex, &ParameterDescriptor), ParameterStoreError> {
        let index = self
            .index(key)
            .ok_or_else(|| ParameterStoreError::UnknownParameter(key.to_owned()))?;
        let descriptor =
            &self.descriptors()[usize::try_from(index.get()).expect("resolved index fits usize")];
        let actual = descriptor.kind().value_type();
        if actual != expected {
            return Err(ParameterStoreError::WrongParameterType {
                parameter: key.to_owned(),
                expected,
                actual,
            });
        }
        Ok((index, descriptor))
    }
}

impl FloatParameter {
    /// Return the schema-local index for low-level event routing.
    #[must_use]
    pub const fn index(self) -> ParameterIndex {
        self.index
    }

    /// Read the current base value without resolving a stable key.
    ///
    /// # Errors
    /// Rejects an unknown index or a handle used with a differently typed schema.
    pub fn value(self, parameters: &ParameterStore) -> Result<f64, ParameterEventValueError> {
        match read(parameters, self.index, ParameterType::Float)? {
            ParameterEventValue::Float(value) => Ok(value),
            _ => unreachable!("read checked the float type"),
        }
    }

    /// Follow base automation without adding modulation or smoothing host ramps.
    ///
    /// # Errors
    /// Rejects a handle that does not identify a float in this block's schema.
    pub fn base_cursor<'events, S>(
        self,
        block: &ProcessBlock<'events, S>,
    ) -> Result<FloatParameterCursor<'events>, ParameterCursorError> {
        block
            .parameters()
            .float_cursor(block.parameter_events(), self.index)
    }

    /// Follow the effective trajectory from this block's consumed controls.
    ///
    /// For opted-in parameters this adds held/timed global modulation and clamps
    /// to the declared domain. Other floats follow only their base trajectory.
    /// No desired control state is sampled independently, so resource-transition
    /// freezes apply to both the initial values and the borrowed events.
    ///
    /// # Errors
    /// Rejects a handle that does not identify a float in this block's schema.
    pub fn cursor<'events, S>(
        self,
        block: &ProcessBlock<'events, S>,
    ) -> Result<ModulatedFloatCursor<'events>, ParameterCursorError> {
        let base = self.base_cursor(block)?;
        if self.modulated {
            let amount = block
                .modulation(self.index)
                .ok_or(ParameterEventValueError::UnknownParameter(self.index))?;
            Ok(self.domain.cursor(
                base,
                block
                    .parameter_events()
                    .modulation_cursor(self.index, amount)?,
            ))
        } else {
            Ok(self.domain.base_cursor(base))
        }
    }
}

impl IntegerParameter {
    /// Return the schema-local index for low-level event routing.
    #[must_use]
    pub const fn index(self) -> ParameterIndex {
        self.0
    }

    /// Read the current base value without resolving a stable key.
    ///
    /// # Errors
    /// Rejects an unknown index or a handle used with a differently typed schema.
    pub fn value(self, parameters: &ParameterStore) -> Result<i64, ParameterEventValueError> {
        match read(parameters, self.0, ParameterType::Integer)? {
            ParameterEventValue::Integer(value) => Ok(value),
            _ => unreachable!("read checked the integer type"),
        }
    }

    /// Follow this block's sample-accurate integer steps without allocation.
    ///
    /// # Errors
    /// Rejects a handle that does not identify an integer in this block's schema.
    pub fn cursor<'events, S>(
        self,
        block: &ProcessBlock<'events, S>,
    ) -> Result<IntegerParameterCursor<'events>, ParameterCursorError> {
        Ok(block
            .parameter_events()
            .integer_cursor(self.0, self.value(block.parameters())?))
    }
}

impl BooleanParameter {
    /// Return the schema-local index for low-level event routing.
    #[must_use]
    pub const fn index(self) -> ParameterIndex {
        self.0
    }

    /// Read the current base value without resolving a stable key.
    ///
    /// # Errors
    /// Rejects an unknown index or a handle used with a differently typed schema.
    pub fn value(self, parameters: &ParameterStore) -> Result<bool, ParameterEventValueError> {
        match read(parameters, self.0, ParameterType::Boolean)? {
            ParameterEventValue::Boolean(value) => Ok(value),
            _ => unreachable!("read checked the Boolean type"),
        }
    }

    /// Follow this block's sample-accurate Boolean steps without allocation.
    ///
    /// # Errors
    /// Rejects a handle that does not identify a Boolean in this block's schema.
    pub fn cursor<'events, S>(
        self,
        block: &ProcessBlock<'events, S>,
    ) -> Result<BooleanParameterCursor<'events>, ParameterCursorError> {
        Ok(block
            .parameter_events()
            .boolean_cursor(self.0, self.value(block.parameters())?))
    }
}

impl ChoiceParameter {
    /// Return the schema-local index for low-level event routing.
    #[must_use]
    pub const fn index(self) -> ParameterIndex {
        self.0
    }

    /// Read the current parameter-local choice index without string lookup.
    ///
    /// # Errors
    /// Rejects an unknown index or a handle used with a differently typed schema.
    pub fn value(
        self,
        parameters: &ParameterStore,
    ) -> Result<ChoiceIndex, ParameterEventValueError> {
        match read(parameters, self.0, ParameterType::Choice)? {
            ParameterEventValue::Choice(value) => Ok(value),
            _ => unreachable!("read checked the choice type"),
        }
    }

    /// Follow this block's sample-accurate choice steps without allocation.
    ///
    /// # Errors
    /// Rejects a handle that does not identify a choice in this block's schema.
    pub fn cursor<'events, S>(
        self,
        block: &ProcessBlock<'events, S>,
    ) -> Result<ChoiceParameterCursor<'events>, ParameterCursorError> {
        Ok(block
            .parameter_events()
            .choice_cursor(self.0, self.value(block.parameters())?))
    }
}

fn read(
    parameters: &ParameterStore,
    index: ParameterIndex,
    expected: ParameterType,
) -> Result<ParameterEventValue, ParameterEventValueError> {
    let value = parameters
        .get_event_value(index)
        .ok_or(ParameterEventValueError::UnknownParameter(index))?;
    let actual = value.value_type();
    if actual != expected {
        return Err(ParameterEventValueError::InvalidValue(
            ParameterValueError::WrongType { expected, actual },
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parameters::{ChoiceOption, ParameterDescriptor};

    #[test]
    fn handles_resolve_types_and_read_all_four_dense_values() {
        let store = ParameterStore::new(&[
            ParameterDescriptor::float("gain", "Gain", 0.0, 2.0, 0.5).unwrap(),
            ParameterDescriptor::integer("voices", "Voices", 1, 16, 4).unwrap(),
            ParameterDescriptor::boolean("enabled", "Enabled", true).unwrap(),
            ParameterDescriptor::choice(
                "mode",
                "Mode",
                vec![
                    ChoiceOption::new("a", "A").unwrap(),
                    ChoiceOption::new("b", "B").unwrap(),
                ],
                "b",
            )
            .unwrap(),
        ])
        .unwrap();
        assert_eq!(
            store.float_parameter("gain").unwrap().value(&store),
            Ok(0.5)
        );
        assert_eq!(
            store.integer_parameter("voices").unwrap().value(&store),
            Ok(4)
        );
        assert_eq!(
            store.boolean_parameter("enabled").unwrap().value(&store),
            Ok(true)
        );
        assert_eq!(
            store.choice_parameter("mode").unwrap().value(&store),
            Ok(ChoiceIndex::new(1))
        );
        assert!(matches!(
            store.float_parameter("missing"),
            Err(ParameterStoreError::UnknownParameter(_))
        ));
        assert!(matches!(
            store.float_parameter("voices"),
            Err(ParameterStoreError::WrongParameterType {
                expected: ParameterType::Float,
                actual: ParameterType::Integer,
                ..
            })
        ));
        let other =
            ParameterStore::new(&[
                ParameterDescriptor::boolean("enabled", "Enabled", false).unwrap()
            ])
            .unwrap();
        assert!(matches!(
            store.float_parameter("gain").unwrap().value(&other),
            Err(ParameterEventValueError::InvalidValue(
                ParameterValueError::WrongType { .. }
            ))
        ));
        assert_eq!(
            store.choice_parameter("mode").unwrap().value(&other),
            Err(ParameterEventValueError::UnknownParameter(
                ParameterIndex::new(3)
            ))
        );
    }
}
