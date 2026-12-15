/*
 * rust_faults_generated.rs
 * Generated Rust fault identifiers.
 */


%if faults_sent:
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum FmFault {
  %for fault, variant, index in faults_sent:
    ${variant} = ${index},
  %endfor
}

impl FmFault {
    pub fn from_raw(value: i32) -> Option<Self> {
        match value {
        %for fault, variant, index in faults_sent:
            ${index} => Some(Self::${variant}),
        %endfor
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
        %for fault, variant, index in faults_sent:
            Self::${variant} => "${fault}",
        %endfor
        }
    }

    pub fn as_raw(self) -> i32 {
        self as i32
    }
}

impl core::convert::TryFrom<i32> for FmFault {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::from_raw(value).ok_or(value)
    }
}

impl From<FmFault> for i32 {
    fn from(value: FmFault) -> Self {
        value.as_raw()
    }
}

pub const FM_FAULT_COUNT: i32 = ${fault_count};
%else:
pub const FM_FAULT_COUNT: i32 = 0;
%endif
%if faults_received:

pub mod received_fault {
  %for faults in faults_received:
    %for fault, index in faults:
    pub const ${fault}: i32 = ${index};
    %endfor
  %endfor
}
%endif
