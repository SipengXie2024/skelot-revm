//! RaceContext - Context wrapper that adds cancel checking capability.
//!
//! Similar to SsaContext pattern, this wrapper adds CancelSource implementation
//! to any ContextTr, allowing cooperative cancellation in race execution.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::ContextSetters;
use context_interface::{
    context::{ContextError, SStoreResult, SelfDestructResult, StateLoad},
    journaled_state::AccountLoad,
    CancelSource, ContextTr, Host,
};
use database_interface::Database;
use delegate::delegate;
use primitives::{Address, Bytes, Log, StorageKey, StorageValue, B256, U256};

/// RaceContext wrapper that adds cancel checking to any Context.
///
/// Uses a reference to AtomicBool for zero-cost sharing (no Arc overhead).
/// Lifetime 'a ties the wrapper to the RaceSlot's cancel signal.
#[derive(Debug)]
pub struct RaceContext<'a, CTX> {
    /// The wrapped inner context
    pub inner: CTX,
    /// Cancel signal reference
    pub cancel: &'a AtomicBool,
}

impl<'a, CTX> RaceContext<'a, CTX> {
    /// Creates a new RaceContext by wrapping an inner context with a cancel signal.
    #[inline]
    pub fn new(inner: CTX, cancel: &'a AtomicBool) -> Self {
        Self { inner, cancel }
    }

    /// Returns a reference to the inner context.
    #[inline]
    pub fn inner(&self) -> &CTX {
        &self.inner
    }

    /// Returns a mutable reference to the inner context.
    #[inline]
    pub fn inner_mut(&mut self) -> &mut CTX {
        &mut self.inner
    }

    /// Consumes the wrapper and returns the inner context.
    #[inline]
    pub fn into_inner(self) -> CTX {
        self.inner
    }
}

// CancelSource - core functionality
impl<CTX> CancelSource for RaceContext<'_, CTX> {
    #[inline]
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

// ContextTr - delegate to inner
impl<CTX: ContextTr> ContextTr for RaceContext<'_, CTX> {
    type Block = CTX::Block;
    type Tx = CTX::Tx;
    type Cfg = CTX::Cfg;
    type Db = CTX::Db;
    type Journal = CTX::Journal;
    type Chain = CTX::Chain;
    type Local = CTX::Local;

    delegate! {
        to self.inner {
            fn tx(&self) -> &Self::Tx;
            fn block(&self) -> &Self::Block;
            fn cfg(&self) -> &Self::Cfg;
            fn journal(&self) -> &Self::Journal;
            fn journal_mut(&mut self) -> &mut Self::Journal;
            fn db(&self) -> &Self::Db;
            fn db_mut(&mut self) -> &mut Self::Db;
            fn chain(&self) -> &Self::Chain;
            fn chain_mut(&mut self) -> &mut Self::Chain;
            fn local(&self) -> &Self::Local;
            fn local_mut(&mut self) -> &mut Self::Local;
            fn error(&mut self) -> &mut Result<(), ContextError<<Self::Db as Database>::Error>>;
            fn tx_journal_mut(&mut self) -> (&Self::Tx, &mut Self::Journal);
            fn tx_local_mut(&mut self) -> (&Self::Tx, &mut Self::Local);
        }
    }
}

// Host - delegate to inner
impl<CTX: ContextTr> Host for RaceContext<'_, CTX> {
    delegate! {
        to self.inner {
            fn basefee(&self) -> U256;
            fn blob_gasprice(&self) -> U256;
            fn gas_limit(&self) -> U256;
            fn difficulty(&self) -> U256;
            fn prevrandao(&self) -> Option<U256>;
            fn block_number(&self) -> U256;
            fn timestamp(&self) -> U256;
            fn beneficiary(&self) -> Address;
            fn chain_id(&self) -> U256;
            fn effective_gas_price(&self) -> U256;
            fn caller(&self) -> Address;
            fn blob_hash(&self, number: usize) -> Option<U256>;
            fn max_initcode_size(&self) -> usize;
            fn block_hash(&mut self, number: u64) -> Option<B256>;
            fn load_account_delegated(&mut self, address: Address) -> Option<StateLoad<AccountLoad>>;
            fn balance(&mut self, address: Address) -> Option<StateLoad<U256>>;
            fn load_account_code(&mut self, address: Address) -> Option<StateLoad<Bytes>>;
            fn load_account_code_hash(&mut self, address: Address) -> Option<StateLoad<B256>>;
            fn sload(&mut self, address: Address, key: StorageKey) -> Option<StateLoad<StorageValue>>;
            fn sstore(&mut self, address: Address, key: StorageKey, value: StorageValue) -> Option<StateLoad<SStoreResult>>;
            fn tload(&mut self, address: Address, key: StorageKey) -> StorageValue;
            fn tstore(&mut self, address: Address, key: StorageKey, value: StorageValue);
            fn log(&mut self, log: Log);
            fn selfdestruct(&mut self, address: Address, target: Address) -> Option<StateLoad<SelfDestructResult>>;
        }
    }
}

// ContextSetters - delegate to inner
impl<CTX: ContextSetters> ContextSetters for RaceContext<'_, CTX> {
    #[inline]
    fn set_tx(&mut self, tx: Self::Tx) {
        self.inner.set_tx(tx)
    }

    #[inline]
    fn set_block(&mut self, block: Self::Block) {
        self.inner.set_block(block)
    }
}
