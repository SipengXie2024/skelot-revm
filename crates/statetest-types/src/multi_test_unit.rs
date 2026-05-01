use serde::Deserialize;
use std::collections::HashMap;

use crate::{AccountInfo, Env, MultiTransactionParts};
use revm::primitives::{Address, Bytes};

/// A single multi-threaded test unit.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct MultiTestUnit {
    /// Test info is optional
    #[serde(default, rename = "_info")]
    pub info: Option<serde_json::Value>,

    pub env: Env,
    pub post: Option<serde_json::Value>,
    pub pre: HashMap<Address, AccountInfo>,
    pub transaction: Vec<MultiTransactionParts>,
    #[serde(default)]
    pub out: Option<Bytes>,
}
