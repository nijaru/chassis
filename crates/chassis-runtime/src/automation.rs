//! Borrowed, bounded process-time base automation and global modulation.
//!
//! [`ParameterEvents`] validates a backend-normalized event slice without
//! copying it. Events are globally sample-sorted and retain equal-offset source
//! order. A linear point reaches its endpoint from the preceding base point in
//! that endpoint's domain: plain units or normalized coordinates before mapping.
//! The implicit anchor remains block offset zero. Normalized linear points need
//! known provenance; normalized sets explicitly seed it after plain edits/loads.
//! After successful processing, [`InstanceRuntime`](crate::runtime::InstanceRuntime)
//! retains each parameter's last point as its next base value. All points lie
//! inside the block; a source ramp spanning blocks must supply clipped local
//! points, including the next block's offset-zero value when its slope continues.
//! Modulation shares source order and the event budget, but sets a separate held
//! amount. Base cursors ignore it; effective composition lives in [`crate::modulation`].

use core::fmt;

use crate::parameters::{
    ChoiceIndex, ParameterControlError, ParameterDescriptor, ParameterEventValueError,
    ParameterIndex, ParameterType,
};

/// A process-time parameter value using setup-resolved dense identity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParameterEventValue {
    /// Finite plain-unit floating-point value.
    Float(f64),
    /// Signed integer value.
    Integer(i64),
    /// Boolean value.
    Boolean(bool),
    /// Parameter-local dense choice identity resolved before processing.
    Choice(ChoiceIndex),
}

impl ParameterEventValue {
    /// Return the value's process-domain type without stable-identity lookup.
    #[must_use]
    pub const fn value_type(self) -> ParameterType {
        match self {
            Self::Float(_) => ParameterType::Float,
            Self::Integer(_) => ParameterType::Integer,
            Self::Boolean(_) => ParameterType::Boolean,
            Self::Choice(_) => ParameterType::Choice,
        }
    }
}

/// The change represented by one parameter event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParameterEventChange {
    /// Establish a normalized float coordinate at the event offset, mapping to plain base.
    NormalizedSet {
        /// Finite source coordinate in 0..=1.
        value: f64,
    },
    /// Interpolate normalized coordinates before mapping to plain base.
    ///
    /// Requires retained normalized provenance or a preceding normalized point.
    /// A preceding plain point clears that eligibility, even at equal value.
    /// The implicit block-start anchor remains offset zero, not sample -1.
    NormalizedLinear {
        /// Finite source endpoint in 0..=1.
        value: f64,
    },
    /// Set the base value at the event's sample offset.
    Set(ParameterEventValue),
    /// Replace the held global additive amount without changing base state.
    Modulate {
        /// Finite plain-unit delta, not a normalized position or increment.
        amount: f64,
    },
    /// Linearly reach the plain-unit floating-point endpoint at the event's offset.
    ///
    /// The segment starts at the preceding point for this parameter. If no
    /// earlier point exists in the block, it starts at the parameter's base
    /// value at offset zero.
    Linear {
        /// Endpoint value at [`ParameterEvent::offset`].
        value: f64,
    },
}

/// One sample-positioned parameter change.
///
/// Realtime events use a schema-local [`ParameterIndex`] rather than a stable
/// string key. Adapters/runtime setup resolve persistent [`ParameterKey`](crate::parameters::ParameterKey)
/// identities to dense indices before entering the process path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterEvent {
    offset: u32,
    parameter: ParameterIndex,
    change: ParameterEventChange,
}

impl ParameterEvent {
    /// Construct an instantaneous parameter set.
    #[must_use]
    pub const fn set(offset: u32, parameter: ParameterIndex, value: ParameterEventValue) -> Self {
        Self {
            offset,
            parameter,
            change: ParameterEventChange::Set(value),
        }
    }

    /// Construct a linear endpoint for one floating-point parameter.
    #[must_use]
    pub const fn linear(offset: u32, parameter: ParameterIndex, value: f64) -> Self {
        Self {
            offset,
            parameter,
            change: ParameterEventChange::Linear { value },
        }
    }

    /// Establish an explicit normalized source anchor, including after a plain edit/load.
    #[must_use]
    pub const fn normalized_set(offset: u32, parameter: ParameterIndex, value: f64) -> Self {
        Self {
            offset,
            parameter,
            change: ParameterEventChange::NormalizedSet { value },
        }
    }

    /// Reach a normalized endpoint from the preceding normalized coordinate.
    ///
    /// Interpolation occurs before forward mapping. Sources with an implicit
    /// sample -1 baseline must clip it to an explicit normalized set at zero.
    #[must_use]
    pub const fn normalized_linear(offset: u32, parameter: ParameterIndex, value: f64) -> Self {
        Self {
            offset,
            parameter,
            change: ParameterEventChange::NormalizedLinear { value },
        }
    }

    /// Replace the held global modulation amount at this sample offset.
    #[must_use]
    pub const fn modulation(offset: u32, parameter: ParameterIndex, amount: f64) -> Self {
        Self {
            offset,
            parameter,
            change: ParameterEventChange::Modulate { amount },
        }
    }

    /// Return the block-relative sample offset.
    #[must_use]
    pub const fn offset(self) -> u32 {
        self.offset
    }

    /// Return the schema-local dense parameter identity.
    #[must_use]
    pub const fn parameter(self) -> ParameterIndex {
        self.parameter
    }

    /// Return the event change.
    #[must_use]
    pub const fn change(self) -> ParameterEventChange {
        self.change
    }
}

/// Validated borrowed parameter events for one process block.
///
/// Construction checks the event count, value shape, finite floating-point
/// values, normalized coordinate bounds, and nondecreasing sample offsets. It
/// does not copy storage or validate indices against a component schema; the active
/// [`ParameterStore`](crate::parameters::ParameterStore) performs that second
/// boundary check before product DSP runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterEvents<'a> {
    events: &'a [ParameterEvent],
    frame_count: u32,
}

impl<'a> ParameterEvents<'a> {
    /// Validate an event slice for one block.
    ///
    /// `max_events` is supplied by the adapter/runtime from its accepted
    /// process bound. No event storage is allocated or copied.
    ///
    /// # Errors
    ///
    /// Returns [`ParameterEventsError`] when the event slice exceeds its bound,
    /// contains malformed values, or is not sample-sorted.
    pub fn new(
        events: &'a [ParameterEvent],
        frame_count: u32,
        max_events: u32,
    ) -> Result<Self, ParameterEventsError> {
        let maximum =
            usize::try_from(max_events).map_err(|_| ParameterEventsError::LimitNotRepresentable)?;
        if events.len() > maximum {
            return Err(ParameterEventsError::TooManyEvents {
                actual: events.len(),
                maximum: max_events,
            });
        }

        let mut previous_offset = None;
        for (index, event) in events.iter().enumerate() {
            if event.offset >= frame_count {
                return Err(ParameterEventsError::OffsetOutOfRange {
                    index,
                    offset: event.offset,
                    frame_count,
                });
            }
            if let Some(previous) = previous_offset
                && event.offset < previous
            {
                return Err(ParameterEventsError::NonMonotonicOffsets {
                    index,
                    previous,
                    actual: event.offset,
                });
            }
            previous_offset = Some(event.offset);

            match event.change {
                ParameterEventChange::NormalizedSet { value }
                | ParameterEventChange::NormalizedLinear { value } => {
                    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                        return Err(ParameterEventsError::InvalidNormalizedValue { index });
                    }
                }
                ParameterEventChange::Set(ParameterEventValue::Float(value))
                | ParameterEventChange::Linear { value }
                | ParameterEventChange::Modulate { amount: value } => {
                    if !value.is_finite() {
                        return Err(ParameterEventsError::NonFiniteValue { index });
                    }
                }
                ParameterEventChange::Set(
                    ParameterEventValue::Integer(_)
                    | ParameterEventValue::Boolean(_)
                    | ParameterEventValue::Choice(_),
                ) => {}
            }
        }

        Ok(Self {
            events,
            frame_count,
        })
    }

    /// Return an empty event list for a specific block size.
    #[must_use]
    pub const fn empty_for_block(frame_count: u32) -> ParameterEvents<'static> {
        ParameterEvents {
            events: &[],
            frame_count,
        }
    }

    /// Return the actual block frame count used during validation.
    #[must_use]
    pub const fn frame_count(self) -> u32 {
        self.frame_count
    }

    /// Return the number of validated events.
    #[must_use]
    pub const fn len(self) -> usize {
        self.events.len()
    }

    /// Return whether no events were supplied.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.events.is_empty()
    }

    /// Iterate events in the source-provided order.
    pub fn iter(self) -> impl Iterator<Item = &'a ParameterEvent> {
        self.events.iter()
    }

    /// Iterate only events targeting one dense parameter index.
    pub fn for_parameter(
        self,
        parameter: ParameterIndex,
    ) -> impl Iterator<Item = &'a ParameterEvent> {
        self.events
            .iter()
            .filter(move |event| event.parameter == parameter)
    }

    pub(crate) fn has_normalized(self) -> bool {
        self.events.iter().any(|event| {
            matches!(
                event.change,
                ParameterEventChange::NormalizedSet { .. }
                    | ParameterEventChange::NormalizedLinear { .. }
            )
        })
    }

    pub(crate) fn mapped_float_cursor(
        self,
        parameter: ParameterIndex,
        initial: f64,
        coordinate: Option<f64>,
        descriptor: &'a ParameterDescriptor,
    ) -> Result<FloatParameterCursor<'a>, ParameterCursorError> {
        let mut cursor = self.cursor(parameter, initial, CursorKind::Base)?;
        cursor.mapping = Some(descriptor);
        cursor.point_coordinate = coordinate;
        Ok(cursor)
    }

    /// Create a lazy plain-only floating-point trajectory cursor for one parameter.
    ///
    /// Normalized points require [`ParameterStore::float_cursor`](crate::parameters::ParameterStore::float_cursor)
    /// or a typed float handle; this explicit-plain-baseline cursor rejects them.
    ///
    /// The caller supplies the validated base value at block offset zero. A
    /// cursor may be queried at nondecreasing offsets only.
    ///
    /// # Errors
    ///
    /// Returns [`ParameterCursorError::NonFiniteInitial`] for a non-finite base
    /// value.
    pub fn float_cursor(
        self,
        parameter: ParameterIndex,
        initial: f64,
    ) -> Result<FloatParameterCursor<'a>, ParameterCursorError> {
        self.cursor(parameter, initial, CursorKind::Base)
    }

    /// Create a step cursor over held global modulation amounts.
    ///
    /// Base sets and linear points are ignored. The caller supplies the held
    /// amount at block start, independently of the parameter's base value.
    ///
    /// # Errors
    ///
    /// Returns [`ParameterCursorError::NonFiniteInitial`] for a non-finite amount.
    pub fn modulation_cursor(
        self,
        parameter: ParameterIndex,
        initial: f64,
    ) -> Result<FloatParameterCursor<'a>, ParameterCursorError> {
        self.cursor(parameter, initial, CursorKind::Modulation)
    }

    /// Create an allocation-free Boolean step cursor.
    ///
    /// Supply the consumed base value at block start. Queries must be
    /// nondecreasing; equal-offset sets retain their source order.
    #[must_use]
    pub fn boolean_cursor(
        self,
        parameter: ParameterIndex,
        initial: bool,
    ) -> BooleanParameterCursor<'a> {
        BooleanParameterCursor(self.step_cursor(parameter, ParameterEventValue::Boolean(initial)))
    }

    /// Create an allocation-free integer step cursor.
    #[must_use]
    pub fn integer_cursor(
        self,
        parameter: ParameterIndex,
        initial: i64,
    ) -> IntegerParameterCursor<'a> {
        IntegerParameterCursor(self.step_cursor(parameter, ParameterEventValue::Integer(initial)))
    }

    /// Create an allocation-free choice step cursor using dense option identities.
    #[must_use]
    pub fn choice_cursor(
        self,
        parameter: ParameterIndex,
        initial: ChoiceIndex,
    ) -> ChoiceParameterCursor<'a> {
        ChoiceParameterCursor(self.step_cursor(parameter, ParameterEventValue::Choice(initial)))
    }

    fn step_cursor(
        self,
        parameter: ParameterIndex,
        initial: ParameterEventValue,
    ) -> StepCursor<'a> {
        StepCursor {
            events: self.events,
            frame_count: self.frame_count,
            parameter,
            next_event: 0,
            value: initial,
            last_query_offset: None,
        }
    }

    fn cursor(
        self,
        parameter: ParameterIndex,
        initial: f64,
        kind: CursorKind,
    ) -> Result<FloatParameterCursor<'a>, ParameterCursorError> {
        if !initial.is_finite() {
            return Err(ParameterCursorError::NonFiniteInitial);
        }
        Ok(FloatParameterCursor {
            kind,
            events: self.events,
            frame_count: self.frame_count,
            parameter,
            next_event: 0,
            point_offset: 0,
            point_value: initial,
            point_coordinate: None,
            mapping: None,
            constant_until: if self.events.is_empty() {
                self.frame_count
            } else {
                0
            },
            last_query_offset: None,
        })
    }
}

#[derive(Clone, Copy)]
enum CursorKind {
    Base,
    Modulation,
}

/// Lazy cursor over a floating-point base trajectory or held modulation.
///
/// The cursor performs no allocation. It consumes only events for its target
/// while preserving the source order of equal-offset events. Store/handle cursors
/// borrow prepared mapping for normalized interpolation; explicit-plain-baseline
/// cursors reject normalized evaluation. Every mapped result is validated.
#[derive(Clone)]
pub struct FloatParameterCursor<'events> {
    kind: CursorKind,
    events: &'events [ParameterEvent],
    frame_count: u32,
    parameter: ParameterIndex,
    next_event: usize,
    point_offset: u32,
    point_value: f64,
    point_coordinate: Option<f64>,
    mapping: Option<&'events ParameterDescriptor>,
    // Exclusive end of a known constant interval; zero if a scan or ramp is needed.
    constant_until: u32,
    last_query_offset: Option<u32>,
}

impl FloatParameterCursor<'_> {
    /// Evaluate the trajectory at one sample offset.
    ///
    /// Values are constant unless the next point is linear. Interpolation uses
    /// that endpoint's domain, mapping normalized coordinates to validated plain
    /// base before returning. No inverse conversion is used.
    ///
    /// # Errors
    ///
    /// Rejects out-of-range/non-monotonic queries, non-float points, missing
    /// mapping/source anchors, and invalid mapped interiors or endpoints.
    /// Direct users must admit the complete event batch against the store before
    /// DSP; cursor checks do not replace whole-batch admission.
    #[inline]
    pub fn value_at(&mut self, offset: u32) -> Result<f64, ParameterCursorError> {
        validate_query(self.frame_count, self.last_query_offset, offset)?;
        if offset < self.constant_until {
            self.last_query_offset = Some(offset);
            return Ok(self.point_value);
        }
        self.advance(offset)
    }

    fn advance(&mut self, offset: u32) -> Result<f64, ParameterCursorError> {
        let mut index = self.next_event;
        while index < self.events.len() {
            let event = &self.events[index];
            if !self.accepts(event) {
                index += 1;
                continue;
            }
            if event.offset > offset {
                break;
            }
            // Do not reuse the old hold interval if applying points fails.
            self.constant_until = 0;
            self.apply_point(index, event)?;
            index += 1;
        }
        self.next_event = index;
        self.last_query_offset = Some(offset);

        // Consumption stops at the next point in this cursor's own family;
        // intervening modulation/other parameters have already been skipped.
        let Some(event) = self.events.get(index) else {
            self.constant_until = self.frame_count;
            return Ok(self.point_value);
        };
        let (start, end, mapping) = match event.change {
            ParameterEventChange::Linear { value } => (self.point_value, value, None),
            ParameterEventChange::NormalizedLinear { value } => {
                let mapping = self
                    .mapping
                    .ok_or(ParameterCursorError::MappingUnavailable)?;
                let start = self
                    .point_coordinate
                    .ok_or(ParameterCursorError::MissingSourceCoordinate)?;
                (start, value, Some(mapping))
            }
            _ => {
                self.constant_until = event.offset;
                return Ok(self.point_value);
            }
        };
        let span = f64::from(event.offset - self.point_offset);
        let progress = f64::from(offset - self.point_offset) / span;
        let value = interpolate(start, end, progress);
        match mapping {
            Some(mapping) => mapping
                .mapped_float(value)
                .map_err(ParameterCursorError::Mapping),
            None => Ok(value),
        }
    }

    fn accepts(&self, event: &ParameterEvent) -> bool {
        event.parameter == self.parameter
            && matches!(
                (self.kind, event.change),
                (
                    CursorKind::Base,
                    ParameterEventChange::Set(_)
                        | ParameterEventChange::Linear { .. }
                        | ParameterEventChange::NormalizedSet { .. }
                        | ParameterEventChange::NormalizedLinear { .. }
                ) | (
                    CursorKind::Modulation,
                    ParameterEventChange::Modulate { .. }
                )
            )
    }

    fn apply_point(
        &mut self,
        index: usize,
        event: &ParameterEvent,
    ) -> Result<(), ParameterCursorError> {
        let coordinate = match event.change {
            ParameterEventChange::NormalizedSet { value } => Some(value),
            ParameterEventChange::NormalizedLinear { value } => {
                if self.mapping.is_none() {
                    return Err(ParameterCursorError::MappingUnavailable);
                }
                if self.point_coordinate.is_none() {
                    return Err(ParameterCursorError::MissingSourceCoordinate);
                }
                Some(value)
            }
            _ => None,
        };
        let value = match event.change {
            ParameterEventChange::NormalizedSet { value }
            | ParameterEventChange::NormalizedLinear { value } => self
                .mapping
                .ok_or(ParameterCursorError::MappingUnavailable)?
                .mapped_float(value)
                .map_err(ParameterCursorError::Mapping)?,
            ParameterEventChange::Set(ParameterEventValue::Float(value))
            | ParameterEventChange::Linear { value }
            | ParameterEventChange::Modulate { amount: value } => value,
            ParameterEventChange::Set(value) => {
                return Err(ParameterCursorError::WrongValueType {
                    index,
                    expected: ParameterType::Float,
                    actual: value.value_type(),
                });
            }
        };
        self.point_offset = event.offset;
        self.point_value = value;
        self.point_coordinate = coordinate;
        Ok(())
    }
}

fn interpolate(start: f64, end: f64, progress: f64) -> f64 {
    if start.is_sign_negative() != end.is_sign_negative() && start != 0.0 && end != 0.0 {
        start.mul_add(1.0 - progress, end * progress)
    } else {
        start + (end - start) * progress
    }
}

/// Lazy Boolean step trajectory over the existing bounded parameter stream.
#[derive(Clone)]
pub struct BooleanParameterCursor<'events>(StepCursor<'events>);

impl BooleanParameterCursor<'_> {
    /// Evaluate at a nondecreasing offset inside the block.
    ///
    /// # Errors
    /// Rejects invalid queries or a point with the wrong value type.
    pub fn value_at(&mut self, offset: u32) -> Result<bool, ParameterCursorError> {
        match self.0.value_at(offset)? {
            ParameterEventValue::Boolean(value) => Ok(value),
            _ => unreachable!("step cursor validates its declared type"),
        }
    }
}

/// Lazy integer step trajectory over the existing bounded parameter stream.
#[derive(Clone)]
pub struct IntegerParameterCursor<'events>(StepCursor<'events>);

impl IntegerParameterCursor<'_> {
    /// Evaluate at a nondecreasing offset inside the block.
    ///
    /// # Errors
    /// Rejects invalid queries or a point with the wrong value type.
    pub fn value_at(&mut self, offset: u32) -> Result<i64, ParameterCursorError> {
        match self.0.value_at(offset)? {
            ParameterEventValue::Integer(value) => Ok(value),
            _ => unreachable!("step cursor validates its declared type"),
        }
    }
}

/// Lazy parameter-local choice trajectory; no stable IDs are read in processing.
#[derive(Clone)]
pub struct ChoiceParameterCursor<'events>(StepCursor<'events>);

impl ChoiceParameterCursor<'_> {
    /// Evaluate at a nondecreasing offset inside the block.
    ///
    /// # Errors
    /// Rejects invalid queries or a point with the wrong value type.
    pub fn value_at(&mut self, offset: u32) -> Result<ChoiceIndex, ParameterCursorError> {
        match self.0.value_at(offset)? {
            ParameterEventValue::Choice(value) => Ok(value),
            _ => unreachable!("step cursor validates its declared type"),
        }
    }
}

#[derive(Clone)]
struct StepCursor<'events> {
    events: &'events [ParameterEvent],
    frame_count: u32,
    parameter: ParameterIndex,
    next_event: usize,
    value: ParameterEventValue,
    last_query_offset: Option<u32>,
}

impl StepCursor<'_> {
    fn value_at(&mut self, offset: u32) -> Result<ParameterEventValue, ParameterCursorError> {
        validate_query(self.frame_count, self.last_query_offset, offset)?;
        while let Some(event) = self.events.get(self.next_event) {
            if event.parameter != self.parameter
                || matches!(event.change, ParameterEventChange::Modulate { .. })
            {
                self.next_event += 1;
                continue;
            }
            if event.offset > offset {
                break;
            }
            let value = match event.change {
                ParameterEventChange::Set(value) => value,
                ParameterEventChange::Linear { value } => ParameterEventValue::Float(value),
                ParameterEventChange::Modulate { .. } => unreachable!("modulation was skipped"),
                ParameterEventChange::NormalizedSet { .. }
                | ParameterEventChange::NormalizedLinear { .. } => {
                    return Err(ParameterCursorError::MappingUnavailable);
                }
            };
            if value.value_type() != self.value.value_type() {
                return Err(ParameterCursorError::WrongValueType {
                    index: self.next_event,
                    expected: self.value.value_type(),
                    actual: value.value_type(),
                });
            }
            self.value = value;
            self.next_event += 1;
        }
        self.last_query_offset = Some(offset);
        Ok(self.value)
    }
}

fn validate_query(
    frame_count: u32,
    previous: Option<u32>,
    offset: u32,
) -> Result<(), ParameterCursorError> {
    if offset >= frame_count {
        return Err(ParameterCursorError::OffsetOutOfRange {
            offset,
            frame_count,
        });
    }
    if let Some(previous) = previous
        && offset < previous
    {
        return Err(ParameterCursorError::NonMonotonicQuery {
            previous,
            actual: offset,
        });
    }
    Ok(())
}

/// Failure while validating a borrowed process event slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterEventsError {
    /// The caller-supplied event bound cannot be represented by platform `usize`.
    LimitNotRepresentable,
    /// The event slice exceeded the caller-supplied bound.
    TooManyEvents {
        /// Actual event count.
        actual: usize,
        /// Accepted maximum.
        maximum: u32,
    },
    /// An event used an offset outside the current block.
    OffsetOutOfRange {
        /// Zero-based event index.
        index: usize,
        /// Invalid offset.
        offset: u32,
        /// Block frame count.
        frame_count: u32,
    },
    /// Source events were not globally nondecreasing by offset.
    NonMonotonicOffsets {
        /// Zero-based event index.
        index: usize,
        /// Previous event offset.
        previous: u32,
        /// Current event offset.
        actual: u32,
    },
    /// A normalized source coordinate was non-finite or outside 0..=1.
    InvalidNormalizedValue {
        /// Zero-based event index.
        index: usize,
    },
    /// A float base value, linear endpoint, or modulation amount was not finite.
    NonFiniteValue {
        /// Zero-based event index.
        index: usize,
    },
}

impl fmt::Display for ParameterEventsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LimitNotRepresentable => {
                formatter.write_str("parameter event limit is not representable on this platform")
            }
            Self::TooManyEvents { actual, maximum } => {
                write!(
                    formatter,
                    "parameter event slice has {actual} entries but {maximum} are allowed"
                )
            }
            Self::OffsetOutOfRange {
                index,
                offset,
                frame_count,
            } => write!(
                formatter,
                "parameter event {index} has offset {offset} outside {frame_count}-frame block"
            ),
            Self::NonMonotonicOffsets {
                index,
                previous,
                actual,
            } => write!(
                formatter,
                "parameter event {index} offset {actual} follows previous offset {previous}"
            ),
            Self::InvalidNormalizedValue { index } => write!(
                formatter,
                "parameter event {index} has an invalid normalized coordinate"
            ),
            Self::NonFiniteValue { index } => {
                write!(formatter, "parameter event {index} has a non-finite value")
            }
        }
    }
}

impl std::error::Error for ParameterEventsError {}

/// Failure while evaluating a parameter trajectory cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterCursorError {
    /// Normalized source points need a consumed store's prepared mapper.
    MappingUnavailable,
    /// A plain-origin baseline/point cannot seed a normalized linear segment.
    MissingSourceCoordinate,
    /// A consumed mapping input/result was invalid, including segment interiors.
    Mapping(ParameterControlError),
    /// Cursor's initial base value or held amount was not finite.
    NonFiniteInitial,
    /// Query offset was outside the validated block.
    OffsetOutOfRange {
        /// Invalid query offset.
        offset: u32,
        /// Block frame count.
        frame_count: u32,
    },
    /// Query offsets must be nondecreasing.
    NonMonotonicQuery {
        /// Earlier query offset.
        previous: u32,
        /// New query offset.
        actual: u32,
    },
    /// A typed handle does not identify a matching parameter in this schema.
    InvalidParameter(ParameterEventValueError),
    /// A point's type did not match its cursor.
    WrongValueType {
        /// Zero-based event index.
        index: usize,
        /// Cursor's value type.
        expected: ParameterType,
        /// Event's value type.
        actual: ParameterType,
    },
}

impl fmt::Display for ParameterCursorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MappingUnavailable => {
                formatter.write_str("normalized trajectory requires a prepared float mapping")
            }
            Self::MissingSourceCoordinate => {
                formatter.write_str("normalized linear segment requires an explicit source anchor")
            }
            Self::Mapping(error) => error.fmt(formatter),
            Self::NonFiniteInitial => formatter.write_str("parameter cursor base is not finite"),
            Self::OffsetOutOfRange {
                offset,
                frame_count,
            } => write!(
                formatter,
                "parameter cursor offset {offset} outside {frame_count}-frame block"
            ),
            Self::NonMonotonicQuery { previous, actual } => write!(
                formatter,
                "parameter cursor offset {actual} follows previous offset {previous}"
            ),
            Self::InvalidParameter(error) => error.fmt(formatter),
            Self::WrongValueType {
                index,
                expected,
                actual,
            } => write!(
                formatter,
                "parameter event {index} is {actual}, not {expected}"
            ),
        }
    }
}

impl From<ParameterEventValueError> for ParameterCursorError {
    fn from(error: ParameterEventValueError) -> Self {
        Self::InvalidParameter(error)
    }
}

impl std::error::Error for ParameterCursorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidParameter(error) => Some(error),
            Self::Mapping(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAIN: ParameterIndex = ParameterIndex::new(0);
    const OTHER: ParameterIndex = ParameterIndex::new(1);

    #[test]
    fn validates_bounded_sorted_events() {
        let events = [
            ParameterEvent::set(0, GAIN, ParameterEventValue::Float(0.5)),
            ParameterEvent::linear(2, GAIN, 1.0),
        ];
        let validated = ParameterEvents::new(&events, 4, 2).expect("events are valid");
        assert_eq!(validated.len(), 2);
        assert_eq!(validated.frame_count(), 4);

        assert_eq!(
            ParameterEvents::new(&events, 4, 1),
            Err(ParameterEventsError::TooManyEvents {
                actual: 2,
                maximum: 1,
            })
        );

        let equal_offset = [
            ParameterEvent::set(1, GAIN, ParameterEventValue::Float(0.25)),
            ParameterEvent::set(1, GAIN, ParameterEventValue::Float(0.75)),
        ];
        let equal_offset =
            ParameterEvents::new(&equal_offset, 4, 2).expect("equal offsets retain source order");
        let mut events = equal_offset.iter();
        assert_eq!(
            events.next().expect("first event exists").change(),
            ParameterEventChange::Set(ParameterEventValue::Float(0.25))
        );
        assert_eq!(
            events.next().expect("second event exists").change(),
            ParameterEventChange::Set(ParameterEventValue::Float(0.75))
        );
    }

    #[test]
    fn discrete_cursors_preserve_timing_source_order_and_types() {
        let choice = ParameterIndex::new(2);
        let events = [
            ParameterEvent::set(1, GAIN, ParameterEventValue::Integer(6)),
            ParameterEvent::set(1, choice, ParameterEventValue::Choice(ChoiceIndex::new(1))),
            ParameterEvent::set(1, GAIN, ParameterEventValue::Integer(7)),
            ParameterEvent::modulation(2, OTHER, 0.5),
            ParameterEvent::set(3, GAIN, ParameterEventValue::Integer(2)),
            ParameterEvent::set(3, choice, ParameterEventValue::Choice(ChoiceIndex::new(0))),
        ];
        let events = ParameterEvents::new(&events, 4, 6).unwrap();
        let mut integers = events.integer_cursor(GAIN, 4);
        let mut choices = events.choice_cursor(choice, ChoiceIndex::new(0));
        for (offset, (integer, choice)) in [(4, 0), (7, 1), (7, 1), (2, 0)].into_iter().enumerate()
        {
            let offset = u32::try_from(offset).unwrap();
            assert_eq!(integers.value_at(offset), Ok(integer));
            assert_eq!(choices.value_at(offset), Ok(ChoiceIndex::new(choice)));
        }
        assert!(matches!(
            integers.value_at(2),
            Err(ParameterCursorError::NonMonotonicQuery { .. })
        ));
        assert!(matches!(
            choices.value_at(4),
            Err(ParameterCursorError::OffsetOutOfRange { .. })
        ));
        let bad = [ParameterEvent::set(
            0,
            GAIN,
            ParameterEventValue::Boolean(true),
        )];
        assert_eq!(
            ParameterEvents::new(&bad, 1, 1)
                .unwrap()
                .integer_cursor(GAIN, 0)
                .value_at(0),
            Err(ParameterCursorError::WrongValueType {
                index: 0,
                expected: ParameterType::Integer,
                actual: ParameterType::Boolean
            })
        );
    }

    #[test]
    fn rejects_malformed_event_order_and_values() {
        let reversed = [
            ParameterEvent::set(2, GAIN, ParameterEventValue::Float(0.5)),
            ParameterEvent::set(1, GAIN, ParameterEventValue::Float(0.25)),
        ];
        assert!(matches!(
            ParameterEvents::new(&reversed, 4, 2),
            Err(ParameterEventsError::NonMonotonicOffsets { .. })
        ));

        let non_finite = [ParameterEvent::linear(0, GAIN, f64::NAN)];
        assert_eq!(
            ParameterEvents::new(&non_finite, 4, 1),
            Err(ParameterEventsError::NonFiniteValue { index: 0 })
        );
    }

    #[test]
    fn cursor_evaluates_sets_and_linear_segments_without_copying() {
        let events = [
            ParameterEvent::set(1, GAIN, ParameterEventValue::Float(0.5)),
            ParameterEvent::set(2, OTHER, ParameterEventValue::Boolean(true)),
            ParameterEvent::linear(3, GAIN, 0.0),
        ];
        let events = ParameterEvents::new(&events, 4, 3).expect("events are valid");
        let mut cursor = events
            .float_cursor(GAIN, 1.0)
            .expect("cursor base is valid");

        assert_eq!(cursor.value_at(0), Ok(1.0));
        assert_eq!(cursor.value_at(1), Ok(0.5));
        assert_eq!(cursor.value_at(2), Ok(0.25));
        assert_eq!(cursor.value_at(3), Ok(0.0));
        assert_eq!(
            cursor.value_at(2),
            Err(ParameterCursorError::NonMonotonicQuery {
                previous: 3,
                actual: 2,
            })
        );
    }

    #[test]
    fn held_float_queries_keep_order_and_consume_the_next_step() {
        let points = [
            ParameterEvent::modulation(2, GAIN, 0.25),
            ParameterEvent::set(4, GAIN, ParameterEventValue::Float(0.5)),
            ParameterEvent::set(4, GAIN, ParameterEventValue::Float(0.25)),
        ];
        let events = ParameterEvents::new(&points, 8, 3).unwrap();
        let mut cursor = events.float_cursor(GAIN, 1.0).unwrap();

        assert_eq!(cursor.value_at(0), Ok(1.0));
        assert_eq!(cursor.value_at(3), Ok(1.0));
        assert_eq!(
            cursor.value_at(2),
            Err(ParameterCursorError::NonMonotonicQuery {
                previous: 3,
                actual: 2
            })
        );
        assert_eq!(cursor.value_at(4), Ok(0.25));
        assert_eq!(cursor.value_at(7), Ok(0.25));
        assert_eq!(
            cursor.value_at(8),
            Err(ParameterCursorError::OffsetOutOfRange {
                offset: 8,
                frame_count: 8
            })
        );
        assert_eq!(
            cursor.value_at(6),
            Err(ParameterCursorError::NonMonotonicQuery {
                previous: 7,
                actual: 6
            })
        );
    }

    #[test]
    fn cursor_interpolates_extreme_finite_endpoints_without_nan() {
        let events = [
            ParameterEvent::set(0, GAIN, ParameterEventValue::Float(-f64::MAX)),
            ParameterEvent::linear(2, GAIN, f64::MAX),
        ];
        let events = ParameterEvents::new(&events, 3, 2).expect("events are finite");
        let mut cursor = events
            .float_cursor(GAIN, 0.0)
            .expect("cursor base is valid");

        assert_eq!(cursor.value_at(0), Ok(-f64::MAX));
        assert!(
            cursor
                .value_at(1)
                .expect("middle point is valid")
                .is_finite()
        );
        assert_eq!(cursor.value_at(2), Ok(f64::MAX));
    }
}
