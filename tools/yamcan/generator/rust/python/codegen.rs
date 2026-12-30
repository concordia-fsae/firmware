//! Prepare per-node Python metadata and enums from the shared binding ABI.

use crate::abi_model::SignalMetadata;
use crate::codegen::{Codegen, GenCodegen};
use crate::network_model::DiscreteValues;

pub(crate) struct PythonCodegen {
    pub(crate) buses: Vec<PythonBus>,
    pub(super) enum_tables: Vec<DiscreteValues>,
    pub(super) duplicate_group: Option<DuplicateGroup>,
    pub(super) sent_faults: Vec<(String, i64)>,
}

impl PythonCodegen {
    pub(crate) fn new() -> Self {
        Self {
            buses: Vec::new(),
            enum_tables: Vec::new(),
            duplicate_group: None,
            sent_faults: Vec::new(),
        }
    }
}

impl GenCodegen<Codegen> for PythonCodegen {
    fn build(mut self, context: &Codegen) -> Self {
        self.buses = context
            .buses()
            .map(|bus| PythonBus {
                name: bus.name(context).into(),
                received: bus
                    .catalog_received(context)
                    .map(|(received, name)| {
                        let frame = context.frame(received.frame);
                        PythonMessage {
                            name,
                            id: frame.arbitration_id,
                            len: frame.payload_length,
                            signals: received
                                .signals(frame)
                                .map(|signal| {
                                    SignalMetadata::new(
                                        signal,
                                        context.display_name(frame, &signal.name),
                                    )
                                })
                                .collect(),
                        }
                    })
                    .collect(),
                transmitted: bus
                    .catalog_transmitted(context)
                    .map(|frame| PythonMessage {
                        name: frame.name.clone(),
                        id: frame.arbitration_id,
                        len: frame.payload_length,
                        signals: frame
                            .value_fields()
                            .map(|signal| SignalMetadata::new(signal, signal.name.clone()))
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        self.enum_tables = context.enum_tables().into_iter().cloned().collect();
        self.duplicate_group = context
            .received()
            .map(|frame| context.sender(frame))
            .find_map(|sender| {
                sender.duplicate_count.map(|count| DuplicateGroup {
                    name: sender.name.clone(),
                    count,
                })
            });
        self.sent_faults = context.sent_faults().collect();
        self
    }
}

pub(super) struct DuplicateGroup {
    pub(super) name: String,
    pub(super) count: u32,
}

pub(crate) struct PythonBus {
    pub(crate) name: String,
    pub(crate) received: Vec<PythonMessage>,
    pub(crate) transmitted: Vec<PythonMessage>,
}

pub(crate) struct PythonMessage {
    pub(crate) name: String,
    pub(crate) id: u32,
    pub(crate) len: u8,
    pub(crate) signals: Vec<SignalMetadata>,
}
