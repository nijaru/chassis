//! Setup-prepared parameter and note routes over ordinary runtime instances.

use core::fmt;

use crate::{
    automation::{ParameterEvent, ParameterEvents},
    buffer::ChannelBuffer,
    events::{
        EventDialect, EventPortDirection, EventPortIndex, EventSink, NoteAddress, NoteEvent,
        NoteEventKind, NoteEvents,
    },
    midi::MidiEvents,
    parameters::ParameterIndex,
    process::{ChannelBufferSlice, ProcessContext, ProcessMode},
    runtime::{InstanceLifecycleError, InstanceProcessError, InstanceRuntime, Process, Processor},
    transport::TransportSnapshot,
};

/// One source parameter mapped to a target parameter on a serial stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParameterRoute {
    pub(super) source: ParameterIndex,
    pub(super) stage: usize,
    pub(super) target: ParameterIndex,
}

impl ParameterRoute {
    /// Map one source parameter index to a target stage and parameter.
    #[must_use]
    pub const fn new(source: ParameterIndex, stage: usize, target: ParameterIndex) -> Self {
        Self {
            source,
            stage,
            target,
        }
    }
}

/// Bounded parameter-routing description for a serial chain.
#[derive(Debug, Clone)]
pub struct ParameterRoutes {
    pub(super) entries: Vec<ParameterRoute>,
    pub(super) max_events_per_stage: u32,
    pub(super) scratch: Vec<Vec<ParameterEvent>>,
}

impl ParameterRoutes {
    /// Construct a route description without resolving stage schemas yet.
    ///
    /// # Errors
    /// Rejects two routes for the same source and stage, or two routes writing
    /// the same target parameter on one stage.
    pub fn new<I>(entries: I, max_events_per_stage: u32) -> Result<Self, RouteError>
    where
        I: IntoIterator<Item = ParameterRoute>,
    {
        let entries: Vec<_> = entries.into_iter().collect();
        for (index, route) in entries.iter().enumerate() {
            for (previous_index, previous) in entries[..index].iter().enumerate() {
                let duplicate = (route.source == previous.source
                    || route.target == previous.target)
                    && route.stage == previous.stage;
                if duplicate {
                    return Err(RouteError::DuplicateParameterRoute {
                        first: previous_index,
                        second: index,
                    });
                }
            }
        }
        Ok(Self {
            entries,
            max_events_per_stage,
            scratch: Vec::new(),
        })
    }
}

/// One source note-port route to a destination note input port.
/// The source None route handles wildcard-port source notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteRoute {
    source: Option<EventPortIndex>,
    destination: EventPortIndex,
}

impl NoteRoute {
    /// Route source notes carrying this optional source port to one target port.
    #[must_use]
    pub const fn new(source: Option<EventPortIndex>, destination: EventPortIndex) -> Self {
        Self {
            source,
            destination,
        }
    }
}

/// Setup-prepared note routes for one borrowed runtime instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRoutes {
    entries: Vec<NoteRoute>,
}

impl NoteRoutes {
    /// Construct note routes, rejecting duplicate source-port mappings.
    ///
    /// # Errors
    /// Returns `RouteError::DuplicateNoteRoute` when two entries use one source.
    pub fn new<I>(entries: I) -> Result<Self, RouteError>
    where
        I: IntoIterator<Item = NoteRoute>,
    {
        let entries: Vec<_> = entries.into_iter().collect();
        for (index, route) in entries.iter().enumerate() {
            if let Some((first, _)) = entries[..index]
                .iter()
                .enumerate()
                .find(|(_, previous)| previous.source == route.source)
            {
                return Err(RouteError::DuplicateNoteRoute {
                    first,
                    second: index,
                });
            }
        }
        Ok(Self { entries })
    }
}

/// Failure preparing, routing or processing a routed block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    /// A routed processing call needs a parameter route description.
    ParameterRoutesMissing,
    /// A parameter route named a stage outside the chain.
    StageOutOfRange {
        /// Route position.
        route: usize,
        /// Requested zero-based stage.
        stage: usize,
    },
    /// A parameter route targeted a parameter absent from that stage schema.
    UnknownParameter {
        /// Route position.
        route: usize,
        /// Zero-based target stage.
        stage: usize,
        /// Missing target parameter.
        parameter: ParameterIndex,
    },
    /// Two parameter routes conflict.
    DuplicateParameterRoute {
        /// Earlier route position.
        first: usize,
        /// Later route position.
        second: usize,
    },
    /// Two note routes conflict on source port.
    DuplicateNoteRoute {
        /// Earlier route position.
        first: usize,
        /// Later route position.
        second: usize,
    },
    /// A stage would receive more routed parameter events than prepared.
    ParameterCapacityExceeded {
        /// Zero-based target stage.
        stage: usize,
        /// Required event count.
        actual: usize,
        /// Prepared maximum.
        maximum: usize,
    },
    /// A source parameter event had no explicit route.
    UnroutedParameter {
        /// Block-relative event offset.
        offset: u32,
        /// Unrouted source parameter.
        parameter: ParameterIndex,
    },
    /// A source note event had no explicit port route.
    UnroutedNotePort {
        /// Block-relative event offset.
        offset: u32,
        /// Unrouted source port, or wildcard when absent.
        port: Option<EventPortIndex>,
    },
    /// A note route target was not an input port supporting semantic notes.
    InvalidNoteTarget {
        /// Route position.
        route: usize,
        /// Invalid destination port.
        port: EventPortIndex,
    },
    /// A routed note stream exceeded the prepared event capacity.
    NoteCapacityExceeded {
        /// Required event count.
        actual: usize,
        /// Prepared maximum.
        maximum: usize,
    },
    /// A source stream and block frame count disagree.
    FrameCountMismatch {
        /// Requested block size.
        expected: u32,
        /// Source stream block size.
        actual: u32,
    },
    /// A sidechain route named a stage outside the chain.
    SidechainStageOutOfRange {
        /// Requested zero-based stage.
        stage: usize,
    },
    /// The designated sidechain stage has no active sidechain input.
    MissingSidechain {
        /// Zero-based designated stage.
        stage: usize,
    },
    /// A chain without a sidechain route received sidechain audio.
    UnexpectedSidechain,
    /// A chain configured with a sidechain route requires sidechain audio.
    SidechainRequired,
    /// A caller sidechain channel length differed from the block.
    SidechainLengthMismatch {
        /// Zero-based stereo channel.
        channel: usize,
        /// Requested frame count.
        expected: usize,
        /// Supplied sample count.
        actual: usize,
    },
    /// Setup storage could not be allocated.
    ScratchAllocation,
    /// The target runtime has no usable activation.
    Inactive,
    /// The target activation ended after a failure.
    ActivationFailed,
    /// The runtime rejected the routed block.
    Runtime(InstanceProcessError),
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParameterRoutesMissing => f.write_str("parameter routes are not configured"),
            Self::StageOutOfRange { route, stage } => {
                write!(f, "parameter route {route} targets missing stage {stage}")
            }
            Self::UnknownParameter {
                route,
                stage,
                parameter,
            } => write!(
                f,
                "parameter route {route} targets unknown parameter {} on stage {stage}",
                parameter.get()
            ),
            Self::DuplicateParameterRoute { first, second } => {
                write!(f, "parameter routes {first} and {second} conflict")
            }
            Self::DuplicateNoteRoute { first, second } => {
                write!(f, "note routes {first} and {second} conflict")
            }
            Self::ParameterCapacityExceeded {
                stage,
                actual,
                maximum,
            } => write!(
                f,
                "stage {stage} receives {actual} parameter events but prepared {maximum}"
            ),
            Self::UnroutedParameter { offset, parameter } => write!(
                f,
                "parameter event at {offset} targets unrouted source parameter {}",
                parameter.get()
            ),
            Self::UnroutedNotePort { offset, port } => write!(
                f,
                "note event at {offset} targets unrouted source port {port:?}"
            ),
            Self::InvalidNoteTarget { route, port } => write!(
                f,
                "note route {route} targets unsupported input port {}",
                port.get()
            ),
            Self::NoteCapacityExceeded { actual, maximum } => {
                write!(
                    f,
                    "note routing needs {actual} events but prepared {maximum}"
                )
            }
            Self::FrameCountMismatch { expected, actual } => {
                write!(
                    f,
                    "source stream describes {actual} frames instead of {expected}"
                )
            }
            Self::SidechainStageOutOfRange { stage } => {
                write!(f, "sidechain route targets missing stage {stage}")
            }
            Self::MissingSidechain { stage } => {
                write!(
                    f,
                    "sidechain route targets stage {stage} without an active sidechain"
                )
            }
            Self::UnexpectedSidechain => f.write_str("chain has no configured sidechain route"),
            Self::SidechainRequired => f.write_str("configured sidechain input is required"),
            Self::SidechainLengthMismatch {
                channel,
                expected,
                actual,
            } => write!(
                f,
                "sidechain channel {channel} has {actual} samples instead of {expected}"
            ),
            Self::ScratchAllocation => f.write_str("route storage allocation failed"),
            Self::Inactive => f.write_str("route target is inactive"),
            Self::ActivationFailed => f.write_str("route target activation failed"),
            Self::Runtime(error) => write!(f, "routed runtime failed: {error}"),
        }
    }
}

impl std::error::Error for RouteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            _ => None,
        }
    }
}

/// Borrowed active runtime with setup-prepared note port routing.
pub struct RoutedInstance<'a, P: Processor> {
    runtime: &'a mut InstanceRuntime<P>,
    routes: Vec<NoteRoute>,
    max_events: u32,
    scratch: Vec<NoteEvent>,
}

impl<'a, P: Processor> RoutedInstance<'a, P> {
    /// Validate note destinations and allocate fixed route scratch.
    ///
    /// # Errors
    /// Rejects an inactive runtime, unsupported destination ports or failed
    /// setup allocation.
    pub fn new(
        runtime: &'a mut InstanceRuntime<P>,
        routes: NoteRoutes,
        max_events: u32,
    ) -> Result<Self, RouteError> {
        runtime.check_processing().map_err(|error| match error {
            InstanceLifecycleError::NotActive => RouteError::Inactive,
            InstanceLifecycleError::ActivationFailed => RouteError::ActivationFailed,
        })?;
        let descriptors = runtime.schema().event_ports();
        for (route_index, route) in routes.entries.iter().enumerate() {
            let valid = usize::try_from(route.destination.get())
                .ok()
                .and_then(|index| descriptors.get(index))
                .is_some_and(|descriptor| {
                    descriptor.direction == EventPortDirection::Input
                        && descriptor.dialects.contains(&EventDialect::Notes)
                });
            if !valid {
                return Err(RouteError::InvalidNoteTarget {
                    route: route_index,
                    port: route.destination,
                });
            }
        }
        let capacity = usize::try_from(max_events).map_err(|_| RouteError::ScratchAllocation)?;
        let mut scratch = Vec::new();
        scratch
            .try_reserve_exact(capacity)
            .map_err(|_| RouteError::ScratchAllocation)?;
        Ok(Self {
            runtime,
            routes: routes.entries,
            max_events,
            scratch,
        })
    }

    /// Inspect activation timing and completed state without releasing the route.
    #[must_use]
    pub fn runtime(&self) -> &InstanceRuntime<P> {
        self.runtime
    }

    /// Reset processor history while retaining the validated routes and event storage.
    /// This forwards [`InstanceRuntime::reset`] without generating note events.
    ///
    /// # Errors
    /// An inactive or failed activation cannot be reset.
    pub fn reset(&mut self) -> Result<(), InstanceLifecycleError> {
        self.runtime.reset()
    }

    /// Route source notes and process one block without an output sink.
    ///
    /// # Errors
    /// Rejects unrouted or over-capacity notes before runtime processing, or
    /// returns the runtime's validation/product error.
    ///
    /// # Panics
    /// Panics only if previously validated route scratch invariants fail.
    pub fn process<S>(
        &mut self,
        frame_count: u32,
        mode: ProcessMode,
        transport: &TransportSnapshot,
        notes: NoteEvents<'_>,
        buffers: &mut [ChannelBuffer<'_, S>],
    ) -> Result<(), RouteError>
    where
        P: Process<S>,
    {
        self.route_notes(frame_count, notes)?;
        let Self {
            runtime,
            scratch,
            max_events,
            ..
        } = self;
        let routed = NoteEvents::new(scratch, frame_count, *max_events)
            .expect("scratch capacity was checked before constructing routed notes");
        let context = ProcessContext::with_events(
            mode,
            transport,
            ParameterEvents::empty_for_block(frame_count),
            routed,
            MidiEvents::empty_for_block(frame_count),
        );
        runtime
            .process(frame_count, context, buffers)
            .map_err(RouteError::Runtime)
    }

    /// Route source notes and process one block through a caller output sink.
    ///
    /// # Errors
    /// Returns route failures before runtime processing or the runtime's
    /// validation/product/output error.
    ///
    /// # Panics
    /// Panics only if previously validated route scratch invariants fail.
    pub fn process_with_output<S>(
        &mut self,
        frame_count: u32,
        mode: ProcessMode,
        transport: &TransportSnapshot,
        notes: NoteEvents<'_>,
        buffers: &mut [ChannelBuffer<'_, S>],
        sink: &mut dyn EventSink,
    ) -> Result<(), RouteError>
    where
        P: Process<S>,
    {
        self.route_notes(frame_count, notes)?;
        let Self {
            runtime,
            scratch,
            max_events,
            ..
        } = self;
        let routed = NoteEvents::new(scratch, frame_count, *max_events)
            .expect("scratch capacity was checked before constructing routed notes");
        let context = ProcessContext::with_events(
            mode,
            transport,
            ParameterEvents::empty_for_block(frame_count),
            routed,
            MidiEvents::empty_for_block(frame_count),
        );
        let mut source = ChannelBufferSlice::new(buffers);
        runtime
            .process_source_with_output(frame_count, context, &mut source, sink)
            .map_err(RouteError::Runtime)
    }

    fn route_notes(&mut self, frame_count: u32, notes: NoteEvents<'_>) -> Result<(), RouteError> {
        if notes.frame_count() != frame_count {
            return Err(RouteError::FrameCountMismatch {
                expected: frame_count,
                actual: notes.frame_count(),
            });
        }
        let maximum =
            usize::try_from(self.max_events).map_err(|_| RouteError::ScratchAllocation)?;
        self.scratch.clear();
        for event in notes.iter() {
            let kind = event.kind();
            let address = kind.address();
            let Some(route) = self
                .routes
                .iter()
                .find(|route| route.source == address.port())
            else {
                return Err(RouteError::UnroutedNotePort {
                    offset: event.offset(),
                    port: address.port(),
                });
            };
            if self.scratch.len() >= maximum {
                return Err(RouteError::NoteCapacityExceeded {
                    actual: self.scratch.len() + 1,
                    maximum,
                });
            }
            let destination = NoteAddress::new(
                route.destination,
                address.note_id(),
                address.channel(),
                address.key(),
            );
            let mapped = match kind {
                NoteEventKind::On { velocity, .. } => NoteEventKind::On {
                    address: destination,
                    velocity,
                },
                NoteEventKind::Off { velocity, .. } => NoteEventKind::Off {
                    address: destination,
                    velocity,
                },
                NoteEventKind::Choke { .. } => NoteEventKind::Choke {
                    address: destination,
                },
                NoteEventKind::Expression { expression, .. } => NoteEventKind::Expression {
                    address: destination,
                    expression,
                },
                NoteEventKind::End { .. } => NoteEventKind::End {
                    address: destination,
                },
            };
            self.scratch.push(NoteEvent::new(event.offset(), mapped));
        }
        Ok(())
    }
}
