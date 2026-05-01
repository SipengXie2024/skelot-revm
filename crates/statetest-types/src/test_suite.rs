use serde::Deserialize;
use std::collections::BTreeMap;

use crate::MultiTestUnit;
use crate::TestUnit;

/// The top level test suite struct
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct TestSuite(pub BTreeMap<String, TestUnit>);

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[allow(missing_docs)]
pub struct MultiTestSuite(pub BTreeMap<String, MultiTestUnit>);
