//! On-chain payment verification behind [`ChainVerifier`].
//!
//! * [`MockChainVerifier`] (default): an in-memory table of transfers that
//!   tests register. Unknown hashes are "not found".
//! * [`JsonRpcChainVerifier`]: **TESTNET ONLY**, off by default
//!   (`WALLET_CHAIN_VERIFIER=testnet`). Before every lookup it asks the node
//!   which network it is and refuses anything but Ethereum Sepolia
//!   (chain id 11155111) and Solana devnet.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::core::error::AppError;

use super::model::Chain;

/// Sepolia chain id, hex as `eth_chainId` returns it.
pub const SEPOLIA_CHAIN_ID_HEX: &str = "0xaa36a7";
/// Solana devnet genesis hash.
pub const SOLANA_DEVNET_GENESIS: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";

/// A native-coin transfer as seen on chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub from: String,
    pub to: String,
    pub amount_base_units: u128,
    /// The transaction executed without error.
    pub success: bool,
}

#[async_trait]
pub trait ChainVerifier: Send + Sync {
    /// The transfer made by `tx_hash` (canonical form), or `None` if unknown.
    async fn lookup(&self, chain: Chain, tx_hash: &str) -> Result<Option<Transfer>, AppError>;
}

/// Validate a tx hash and return its canonical form
/// (EVM: lowercase `0x` + 64 hex; Solana: base58 of 64 bytes).
pub fn normalize_tx_hash(chain: Chain, raw: &str) -> Result<String, AppError> {
    let bad = || AppError::bad_request("invalid tx_hash");
    match chain {
        Chain::Evm => {
            let hex = raw.strip_prefix("0x").ok_or_else(bad)?;
            if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad());
            }
            Ok(format!("0x{}", hex.to_ascii_lowercase()))
        }
        Chain::Solana => {
            if raw.len() > 100 {
                return Err(bad());
            }
            let bytes = bs58::decode(raw).into_vec().map_err(|_| bad())?;
            if bytes.len() != 64 {
                return Err(bad());
            }
            Ok(raw.to_string())
        }
    }
}

fn same_address(chain: Chain, a: &str, b: &str) -> bool {
    match chain {
        Chain::Evm => a.eq_ignore_ascii_case(b),
        Chain::Solana => a == b,
    }
}

/// Check a looked-up transfer pays the platform enough, from a linked wallet.
pub fn check_transfer(
    chain: Chain,
    transfer: &Transfer,
    expected_to: &str,
    min_amount: u128,
    linked_addresses: &[String],
) -> Result<(), AppError> {
    if !transfer.success {
        return Err(AppError::bad_request("transaction failed or is not final"));
    }
    if !same_address(chain, &transfer.to, expected_to) {
        return Err(AppError::bad_request(
            "transaction does not pay the platform address",
        ));
    }
    if transfer.amount_base_units < min_amount {
        return Err(AppError::bad_request(
            "transaction amount is below the quote",
        ));
    }
    if !linked_addresses
        .iter()
        .any(|a| same_address(chain, a, &transfer.from))
    {
        return Err(AppError::bad_request(
            "transaction sender is not one of your linked wallets",
        ));
    }
    Ok(())
}

/// In-memory verifier for tests and local dev.
#[derive(Default)]
pub struct MockChainVerifier {
    txs: Mutex<HashMap<(Chain, String), Transfer>>,
}

impl MockChainVerifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Make `tx_hash` (any accepted spelling) resolve to `transfer`.
    pub fn insert(&self, chain: Chain, tx_hash: &str, transfer: Transfer) {
        let hash = normalize_tx_hash(chain, tx_hash).expect("valid mock tx hash");
        self.txs.lock().unwrap().insert((chain, hash), transfer);
    }
}

#[async_trait]
impl ChainVerifier for MockChainVerifier {
    async fn lookup(&self, chain: Chain, tx_hash: &str) -> Result<Option<Transfer>, AppError> {
        let Ok(hash) = normalize_tx_hash(chain, tx_hash) else {
            return Ok(None);
        };
        Ok(self.txs.lock().unwrap().get(&(chain, hash)).cloned())
    }
}

/// One JSON-RPC call. A trait so tests can replay recorded node answers.
#[async_trait]
pub trait RpcTransport: Send + Sync {
    /// The `result` of `method(params)` at `url` (`null` when absent).
    async fn call(&self, url: &str, method: &str, params: Value) -> Result<Value, AppError>;
}

/// `reqwest` transport with a short timeout.
pub struct HttpTransport {
    client: reqwest::Client,
}

impl HttpTransport {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("http client");
        HttpTransport { client }
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl RpcTransport for HttpTransport {
    async fn call(&self, url: &str, method: &str, params: Value) -> Result<Value, AppError> {
        let res: Value = self
            .client
            .post(url)
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("rpc {method}: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("rpc {method}: {e}")))?;
        if let Some(err) = res.get("error") {
            return Err(AppError::Upstream(format!("rpc {method}: {err}")));
        }
        Ok(res.get("result").cloned().unwrap_or(Value::Null))
    }
}

/// TESTNET-ONLY JSON-RPC verifier (Sepolia + Solana devnet).
pub struct JsonRpcChainVerifier<T: RpcTransport> {
    transport: T,
    evm_url: String,
    solana_url: String,
}

impl<T: RpcTransport> JsonRpcChainVerifier<T> {
    pub fn new(transport: T, evm_url: &str, solana_url: &str) -> Self {
        JsonRpcChainVerifier {
            transport,
            evm_url: evm_url.to_string(),
            solana_url: solana_url.to_string(),
        }
    }
}

#[async_trait]
impl<T: RpcTransport> ChainVerifier for JsonRpcChainVerifier<T> {
    async fn lookup(&self, chain: Chain, tx_hash: &str) -> Result<Option<Transfer>, AppError> {
        match chain {
            Chain::Evm => self.lookup_evm(tx_hash).await,
            Chain::Solana => self.lookup_solana(tx_hash).await,
        }
    }
}

fn malformed(what: &str) -> AppError {
    AppError::Upstream(format!("malformed rpc answer: {what}"))
}

impl<T: RpcTransport> JsonRpcChainVerifier<T> {
    async fn lookup_evm(&self, hash: &str) -> Result<Option<Transfer>, AppError> {
        let url = &self.evm_url;
        let chain_id = self.transport.call(url, "eth_chainId", json!([])).await?;
        if chain_id.as_str() != Some(SEPOLIA_CHAIN_ID_HEX) {
            return Err(AppError::Upstream(
                "evm node is not the Sepolia testnet; refusing".into(),
            ));
        }
        let tx = self
            .transport
            .call(url, "eth_getTransactionByHash", json!([hash]))
            .await?;
        if tx.is_null() {
            return Ok(None);
        }
        let field = |k: &str| {
            tx.get(k)
                .and_then(Value::as_str)
                .ok_or_else(|| malformed(k))
        };
        let from = field("from")?.to_ascii_lowercase();
        // Contract creation has no `to`.
        let to = tx
            .get("to")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let value = field("value")?;
        let amount = u128::from_str_radix(value.trim_start_matches("0x"), 16)
            .map_err(|_| malformed("value"))?;
        let receipt = self
            .transport
            .call(url, "eth_getTransactionReceipt", json!([hash]))
            .await?;
        let success = receipt.get("status").and_then(Value::as_str) == Some("0x1");
        Ok(Some(Transfer {
            from,
            to,
            amount_base_units: amount,
            success,
        }))
    }

    async fn lookup_solana(&self, signature: &str) -> Result<Option<Transfer>, AppError> {
        let url = &self.solana_url;
        let genesis = self
            .transport
            .call(url, "getGenesisHash", json!([]))
            .await?;
        if genesis.as_str() != Some(SOLANA_DEVNET_GENESIS) {
            return Err(AppError::Upstream(
                "solana node is not devnet (testnet only); refusing".into(),
            ));
        }
        let tx = self
            .transport
            .call(
                url,
                "getTransaction",
                json!([signature, { "encoding": "jsonParsed", "commitment": "finalized",
                                    "maxSupportedTransactionVersion": 0 }]),
            )
            .await?;
        if tx.is_null() {
            return Ok(None);
        }
        let meta = tx
            .get("meta")
            .filter(|m| m.is_object())
            .ok_or_else(|| malformed("meta"))?;
        let err = meta.get("err").ok_or_else(|| malformed("meta.err"))?;
        let instructions = tx
            .pointer("/transaction/message/instructions")
            .and_then(Value::as_array)
            .ok_or_else(|| malformed("instructions"))?;
        let info = instructions
            .iter()
            .find(|i| {
                i.get("program").and_then(Value::as_str) == Some("system")
                    && i.pointer("/parsed/type").and_then(Value::as_str) == Some("transfer")
            })
            .and_then(|i| i.pointer("/parsed/info"))
            .ok_or_else(|| malformed("no system transfer"))?;
        let text = |k: &str| {
            info.get(k)
                .and_then(Value::as_str)
                .ok_or_else(|| malformed(k))
        };
        Ok(Some(Transfer {
            from: text("source")?.to_string(),
            to: text("destination")?.to_string(),
            amount_base_units: info
                .get("lamports")
                .and_then(Value::as_u64)
                .ok_or_else(|| malformed("lamports"))? as u128,
            success: err.is_null(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::wallet::mock::{EvmTestKey, SolanaTestKey};

    const EVM_HASH: &str = "0x88df016429689c079f3b2f6ad39fa052532c56795b733da78a91ebe6a713944b";

    fn sol_hash() -> String {
        bs58::encode([5u8; 64]).into_string()
    }

    #[test]
    fn tx_hashes_are_validated_and_canonicalised() {
        assert_eq!(
            normalize_tx_hash(Chain::Evm, &EVM_HASH.to_uppercase().replace("0X", "0x")).unwrap(),
            EVM_HASH
        );
        assert_eq!(
            normalize_tx_hash(Chain::Solana, &sol_hash()).unwrap(),
            sol_hash()
        );
        let short_sol = bs58::encode([5u8; 32]).into_string();
        for (chain, bad) in [
            (Chain::Evm, ""),
            (Chain::Evm, "0x1234"),
            (Chain::Evm, &EVM_HASH[2..]),
            (
                Chain::Evm,
                "0xzz8df016429689c079f3b2f6ad39fa052532c56795b733da78a91ebe6a713944",
            ),
            (Chain::Solana, ""),
            (Chain::Solana, short_sol.as_str()),
            (Chain::Solana, "0OIl"),
            (Chain::Solana, &"1".repeat(300)),
        ] {
            assert!(normalize_tx_hash(chain, bad).is_err(), "{chain:?} {bad:?}");
        }
    }

    fn transfer(from: &str, to: &str, amount: u128) -> Transfer {
        Transfer {
            from: from.into(),
            to: to.into(),
            amount_base_units: amount,
            success: true,
        }
    }

    #[test]
    fn transfer_must_be_successful_to_the_platform_from_a_linked_wallet_and_enough() {
        let me = EvmTestKey::new(1).address();
        let platform = EvmTestKey::new(9).address();
        let linked = vec![me.clone()];
        let ok = transfer(&me.to_uppercase().replace("0X", "0x"), &platform, 100);
        check_transfer(Chain::Evm, &ok, &platform, 100, &linked).unwrap();
        check_transfer(
            Chain::Evm,
            &transfer(&me, &platform, 101),
            &platform,
            100,
            &linked,
        )
        .unwrap();

        let stranger = EvmTestKey::new(2).address();
        let failed = Transfer {
            success: false,
            ..ok.clone()
        };
        for (t, why) in [
            (failed, "reverted"),
            (transfer(&me, &platform, 99), "too small"),
            (transfer(&me, &stranger, 100), "wrong recipient"),
            (transfer(&stranger, &platform, 100), "unlinked sender"),
        ] {
            assert!(
                check_transfer(Chain::Evm, &t, &platform, 100, &linked).is_err(),
                "{why}"
            );
        }
        assert!(check_transfer(Chain::Evm, &ok, &platform, 100, &[]).is_err());
    }

    #[test]
    fn solana_addresses_compare_exactly() {
        let me = SolanaTestKey::new(1).address();
        let platform = SolanaTestKey::new(9).address();
        let t = transfer(&me, &platform, 5);
        check_transfer(Chain::Solana, &t, &platform, 5, std::slice::from_ref(&me)).unwrap();
        let t2 = transfer(&me.to_lowercase(), &platform, 5);
        assert!(check_transfer(Chain::Solana, &t2, &platform, 5, &[me]).is_err());
    }

    #[tokio::test]
    async fn mock_verifier_finds_only_registered_transfers_per_chain() {
        let mock = MockChainVerifier::new();
        let t = transfer("0xa", "0xb", 1);
        mock.insert(
            Chain::Evm,
            &EVM_HASH.to_uppercase().replace("0X", "0x"),
            t.clone(),
        );
        assert_eq!(mock.lookup(Chain::Evm, EVM_HASH).await.unwrap(), Some(t));
        assert_eq!(mock.lookup(Chain::Solana, EVM_HASH).await.unwrap(), None);
        assert_eq!(mock.lookup(Chain::Evm, &sol_hash()).await.unwrap(), None);
    }

    /// Replays canned answers keyed by method; records every call.
    struct Recorded {
        answers: HashMap<&'static str, Value>,
        calls: Mutex<Vec<(String, String)>>,
    }

    impl Recorded {
        fn new(answers: &[(&'static str, Value)]) -> Self {
            Recorded {
                answers: answers.iter().cloned().collect(),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl RpcTransport for Recorded {
        async fn call(&self, url: &str, method: &str, _params: Value) -> Result<Value, AppError> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), method.to_string()));
            Ok(self.answers.get(method).cloned().unwrap_or(Value::Null))
        }
    }

    fn evm_answers(chain_id: &str, status: &str) -> Vec<(&'static str, Value)> {
        vec![
            ("eth_chainId", json!(chain_id)),
            (
                "eth_getTransactionByHash",
                json!({
                    "hash": EVM_HASH,
                    "from": "0xAAAA000000000000000000000000000000000001",
                    "to": "0xBBBB000000000000000000000000000000000002",
                    "value": "0xde0b6b3a7640000",
                }),
            ),
            ("eth_getTransactionReceipt", json!({ "status": status })),
        ]
    }

    #[tokio::test]
    async fn json_rpc_reads_a_sepolia_native_transfer() {
        let v =
            JsonRpcChainVerifier::new(Recorded::new(&evm_answers("0xaa36a7", "0x1")), "evm", "sol");
        let t = v.lookup(Chain::Evm, EVM_HASH).await.unwrap().unwrap();
        assert_eq!(t.from, "0xaaaa000000000000000000000000000000000001");
        assert_eq!(t.to, "0xbbbb000000000000000000000000000000000002");
        assert_eq!(t.amount_base_units, 1_000_000_000_000_000_000);
        assert!(t.success);
        let calls = v.transport.calls.lock().unwrap();
        assert!(calls.iter().all(|(url, _)| url == "evm"));
    }

    #[tokio::test]
    async fn json_rpc_marks_reverted_and_pending_transactions_unsuccessful() {
        let v = JsonRpcChainVerifier::new(Recorded::new(&evm_answers("0xaa36a7", "0x0")), "e", "s");
        assert!(
            !v.lookup(Chain::Evm, EVM_HASH)
                .await
                .unwrap()
                .unwrap()
                .success
        );
        let mut pending = evm_answers("0xaa36a7", "0x1");
        pending[2].1 = Value::Null;
        let v = JsonRpcChainVerifier::new(Recorded::new(&pending), "e", "s");
        assert!(
            !v.lookup(Chain::Evm, EVM_HASH)
                .await
                .unwrap()
                .unwrap()
                .success
        );
    }

    #[tokio::test]
    async fn json_rpc_refuses_mainnet_and_other_networks() {
        let v = JsonRpcChainVerifier::new(Recorded::new(&evm_answers("0x1", "0x1")), "e", "s");
        let err = v.lookup(Chain::Evm, EVM_HASH).await.unwrap_err();
        assert!(err.to_string().contains("testnet"), "{err}");
        let calls = v.transport.calls.lock().unwrap().len();
        assert_eq!(calls, 1, "must not look the tx up on a non-testnet node");

        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[(
                "getGenesisHash",
                json!("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d"),
            )]),
            "e",
            "s",
        );
        assert!(v.lookup(Chain::Solana, &sol_hash()).await.is_err());
    }

    #[tokio::test]
    async fn json_rpc_unknown_transaction_is_none() {
        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[("eth_chainId", json!("0xaa36a7"))]),
            "e",
            "s",
        );
        assert_eq!(v.lookup(Chain::Evm, EVM_HASH).await.unwrap(), None);
        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[("getGenesisHash", json!(SOLANA_DEVNET_GENESIS))]),
            "e",
            "s",
        );
        assert_eq!(v.lookup(Chain::Solana, &sol_hash()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn json_rpc_reads_a_devnet_system_transfer() {
        let tx = json!({
            "meta": { "err": null },
            "transaction": { "message": { "instructions": [
                { "program": "spl-memo", "parsed": "hello" },
                { "program": "system", "parsed": { "type": "transfer", "info": {
                    "source": "Src1111", "destination": "Dst2222", "lamports": 2_500_000u64
                } } }
            ] } }
        });
        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[
                ("getGenesisHash", json!(SOLANA_DEVNET_GENESIS)),
                ("getTransaction", tx.clone()),
            ]),
            "e",
            "s",
        );
        let t = v.lookup(Chain::Solana, &sol_hash()).await.unwrap().unwrap();
        assert_eq!(t, transfer("Src1111", "Dst2222", 2_500_000));
        assert!(v
            .transport
            .calls
            .lock()
            .unwrap()
            .iter()
            .all(|(u, _)| u == "s"));

        let mut failed = tx;
        failed["meta"]["err"] = json!({ "InstructionError": [0, "Custom"] });
        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[
                ("getGenesisHash", json!(SOLANA_DEVNET_GENESIS)),
                ("getTransaction", failed),
            ]),
            "e",
            "s",
        );
        assert!(
            !v.lookup(Chain::Solana, &sol_hash())
                .await
                .unwrap()
                .unwrap()
                .success
        );
    }

    #[tokio::test]
    async fn json_rpc_malformed_answers_are_upstream_errors_not_panics() {
        let mut answers = evm_answers("0xaa36a7", "0x1");
        answers[1].1 = json!({ "from": 5, "value": "0xnothex" });
        let v = JsonRpcChainVerifier::new(Recorded::new(&answers), "e", "s");
        assert!(v.lookup(Chain::Evm, EVM_HASH).await.is_err());
        let v = JsonRpcChainVerifier::new(
            Recorded::new(&[
                ("getGenesisHash", json!(SOLANA_DEVNET_GENESIS)),
                ("getTransaction", json!({"meta": {}})),
            ]),
            "e",
            "s",
        );
        assert!(v.lookup(Chain::Solana, &sol_hash()).await.is_err());
    }
}
