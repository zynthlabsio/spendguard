#![cfg(test)]

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events, Ledger, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    xdr::{ContractEventBody, ScVal},
    IntoVal, String, Symbol,
};

const XLM: i128 = 10_000_000;
const T0: u64 = 1_700_000_000;

fn setup() -> (Env, Address, Address, Address, Address, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(T0);
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let agent = Address::generate(&env);
    let m1 = Address::generate(&env);
    let m2 = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(admin).address();
    let contract_id = env.register(SpendGuard, (owner.clone(), token.clone()));
    StellarAssetClient::new(&env, &token).mint(&contract_id, &(1000 * XLM));
    (env, contract_id, token, owner, agent, m1, m2)
}

fn configure(env: &Env, contract_id: &Address, agent: &Address, m1: &Address, m2: &Address) {
    let client = SpendGuardClient::new(env, contract_id);
    client.set_agent(agent);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    client.add_merchant(m1, &Symbol::new(env, "api"), &(50 * XLM));
    client.add_merchant(m2, &Symbol::new(env, "compute"), &(30 * XLM));
}

fn memo(env: &Env) -> String {
    String::from_str(env, "api-call")
}

// 1. Constructor: owner/token tersimpan, policy default 0, paused=false.
#[test]
fn test_constructor_defaults() {
    let (env, contract_id, token, owner, _agent, _m1, _m2) = setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    let p = client.policy();
    assert_eq!(p.owner, owner);
    assert_eq!(p.token, token);
    assert_eq!(p.agent, None);
    assert_eq!(p.daily_budget, 0);
    assert_eq!(p.per_tx_cap, 0);
    assert_eq!(p.spent_today, 0);
    assert_eq!(p.paused, false);
}

// 2. Owner set agent + policy + add merchant -> view mengembalikan nilai persis.
#[test]
fn test_setup_views() {
    let (env, contract_id, _token, owner, agent, m1, m2) = setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    client.set_agent(&agent);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    client.add_merchant(&m1, &Symbol::new(&env, "api"), &(50 * XLM));
    let p = client.policy();
    assert_eq!(p.owner, owner);
    assert_eq!(p.agent, Some(agent));
    assert_eq!(p.daily_budget, 100 * XLM);
    assert_eq!(p.per_tx_cap, 40 * XLM);
    let mp = client.merchant(&m1).unwrap();
    assert_eq!(mp.category, Symbol::new(&env, "api"));
    assert_eq!(mp.cap_per_day, 50 * XLM);
    assert_eq!(mp.spent_today, 0);
    assert_eq!(client.merchant(&m2), None);
    let r = client.remaining();
    assert_eq!(r.daily_budget, 100 * XLM);
    assert_eq!(r.daily_remaining, 100 * XLM);
    assert_eq!(r.spent_today, 0);
}

// 3. Happy path pay: saldo merchant naik, SpentToday naik, event pay terbit.
#[test]
fn test_pay_happy_path() {
    let (env, contract_id, token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    let token_client = TokenClient::new(&env, &token);
    let before = token_client.balance(&contract_id);
    client.pay(&m1, &(10 * XLM), &memo(&env));
    // Event pay terbit — dibaca LANGSUNG setelah pay, karena host test
    // hanya menyimpan event dari invokasi terakhir (view call sesudahnya
    // akan mengosongkan daftar ini).
    let events = env.events().all().filter_by_contract(&contract_id);
    assert_eq!(events.events().len(), 1);
    let ev = events.events().last().unwrap();
    let ContractEventBody::V0(v0) = &ev.body;
    assert_eq!(v0.topics.len(), 2);
    assert_eq!(
        v0.topics[0],
        ScVal::Symbol("pay".try_into().unwrap())
    );
    assert_eq!(token_client.balance(&m1), 10 * XLM);
    assert_eq!(token_client.balance(&contract_id), before - 10 * XLM);
    assert_eq!(client.spent_today(), 10 * XLM);
    assert_eq!(client.merchant(&m1).unwrap().spent_today, 10 * XLM);
    assert_eq!(client.remaining().daily_remaining, 90 * XLM);
}

// 4. Reset harian: majukan ledger >24 jam -> SpentToday 0, pay yang mentok kini lolos.
#[test]
fn test_daily_reset() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    client.pay(&m1, &(40 * XLM), &memo(&env));
    client.pay(&m1, &(10 * XLM), &memo(&env)); // merchant cap 50 tercapai
    client.pay(&m2, &(30 * XLM), &memo(&env)); // total 80
    // 40 XLM lagi lolos per-tx cap tapi mentok budget harian (80+40 > 100).
    assert_eq!(
        client.try_pay(&m1, &(40 * XLM), &memo(&env)),
        Err(Ok(SpendGuardError::DailyBudgetExceeded))
    );
    env.ledger().set_timestamp(T0 + 86_400 + 1);
    assert_eq!(client.spent_today(), 0);
    assert_eq!(client.merchant(&m1).unwrap().spent_today, 0);
    assert_eq!(client.remaining().daily_remaining, 100 * XLM);
    client.pay(&m1, &(40 * XLM), &memo(&env)); // kini lolos lagi
    assert_eq!(client.spent_today(), 40 * XLM);
}

// 5. Pay merchant tidak terdaftar -> MerchantNotAllowed, dana tidak bergerak.
#[test]
fn test_pay_unregistered_merchant() {
    let (env, contract_id, token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    let token_client = TokenClient::new(&env, &token);
    let stranger = Address::generate(&env);
    let before = token_client.balance(&contract_id);
    assert_eq!(
        client.try_pay(&stranger, &(1 * XLM), &memo(&env)),
        Err(Ok(SpendGuardError::MerchantNotAllowed))
    );
    assert_eq!(token_client.balance(&contract_id), before);
    assert_eq!(client.spent_today(), 0);
}

// 6. Amount > per_tx_cap -> PerTxCapExceeded.
#[test]
fn test_pay_per_tx_cap() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    assert_eq!(
        client.try_pay(&m1, &(40 * XLM + 1), &memo(&env)),
        Err(Ok(SpendGuardError::PerTxCapExceeded))
    );
    assert_eq!(client.spent_today(), 0);
    // tepat di cap lolos
    client.pay(&m1, &(40 * XLM), &memo(&env));
    assert_eq!(client.spent_today(), 40 * XLM);
}

// 7. Kumulatif > daily_budget -> DailyBudgetExceeded; == budget lolos, +1 ditolak.
#[test]
fn test_pay_daily_budget_boundary() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    // Cap merchant dinaikkan supaya batas yang diuji benar-benar budget harian.
    client.set_agent(&agent);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    client.add_merchant(&m1, &Symbol::new(&env, "api"), &(60 * XLM));
    client.add_merchant(&m2, &Symbol::new(&env, "compute"), &(60 * XLM));
    client.pay(&m1, &(40 * XLM), &memo(&env));
    client.pay(&m2, &(30 * XLM), &memo(&env));
    client.pay(&m2, &(30 * XLM), &memo(&env)); // total 100 == budget, lolos
    assert_eq!(client.spent_today(), 100 * XLM);
    assert_eq!(
        client.try_pay(&m1, &1, &memo(&env)),
        Err(Ok(SpendGuardError::DailyBudgetExceeded))
    );
    assert_eq!(client.spent_today(), 100 * XLM);
}

// 8. Kumulatif merchant > cap merchant -> MerchantCapExceeded, budget global cukup.
#[test]
fn test_pay_merchant_cap() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    client.pay(&m2, &(30 * XLM), &memo(&env)); // cap m2 = 30 tercapai
    assert_eq!(
        client.try_pay(&m2, &1, &memo(&env)),
        Err(Ok(SpendGuardError::MerchantCapExceeded))
    );
    // budget global masih 70 tersisa; merchant lain tetap bisa dibayar
    client.pay(&m1, &(10 * XLM), &memo(&env));
    assert_eq!(client.spent_today(), 40 * XLM);
}

// 9. Paused -> pay ditolak Paused; unpause -> lolos lagi.
#[test]
fn test_pause_blocks_pay() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    client.pause();
    assert_eq!(client.policy().paused, true);
    assert_eq!(
        client.try_pay(&m1, &(1 * XLM), &memo(&env)),
        Err(Ok(SpendGuardError::Paused))
    );
    assert_eq!(client.spent_today(), 0);
    client.unpause();
    assert_eq!(client.policy().paused, false);
    client.pay(&m1, &(1 * XLM), &memo(&env));
    assert_eq!(client.spent_today(), 1 * XLM);
}

// 10. Amount 0 / negatif -> ditolak.
#[test]
fn test_pay_invalid_amount() {
    let (env, contract_id, _token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    assert_eq!(
        client.try_pay(&m1, &0, &memo(&env)),
        Err(Ok(SpendGuardError::InvalidAmount))
    );
    assert_eq!(
        client.try_pay(&m1, &-5, &memo(&env)),
        Err(Ok(SpendGuardError::InvalidAmount))
    );
    assert_eq!(client.spent_today(), 0);
}

// ---- auth tests: env tanpa mock_all_auths, auth eksplisit via mock_auths ----

fn strict_setup() -> (Env, Address, Address, Address, Address, Address, Address) {
    let env = Env::default();
    env.ledger().set_timestamp(T0);
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let agent = Address::generate(&env);
    let m1 = Address::generate(&env);
    let m2 = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let contract_id = Address::generate(&env);
    // Auth yang diizinkan: mint dana ke kontrak + constructor oleh owner.
    env.mock_auths(&[
        MockAuth {
            address: &admin,
            invoke: &MockAuthInvoke {
                contract: &token,
                fn_name: "mint",
                args: (contract_id.clone(), 1000 * XLM).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "__constructor",
                args: (owner.clone(), token.clone()).into_val(&env),
                sub_invokes: &[],
            },
        },
    ]);
    env.register_at(&contract_id, SpendGuard, (owner.clone(), token.clone()));
    StellarAssetClient::new(&env, &token).mint(&contract_id, &(1000 * XLM));
    (env, contract_id, token, owner, agent, m1, m2)
}


// 11. Non-owner set_policy/add_merchant/pause/withdraw -> gagal auth.
#[test]
fn test_non_owner_cannot_admin() {
    let (env, contract_id, _token, owner, agent, m1, m2) = strict_setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    // Tanpa mock auth untuk stranger, semua panggilan owner-only gagal.
    assert!(client.try_set_policy(&(100 * XLM), &(40 * XLM)).is_err());
    assert!(client
        .try_add_merchant(&m1, &Symbol::new(&env, "api"), &(50 * XLM))
        .is_err());
    assert!(client.try_pause().is_err());
    assert!(client.try_withdraw(&(1 * XLM)).is_err());
    // Owner dengan mock auth yang benar BISA (bukti mock-nya bekerja).
    env.mock_auths(&[MockAuth {
        address: &owner,
        invoke: &MockAuthInvoke {
            contract: &contract_id,
            fn_name: "set_policy",
            args: (100 * XLM, 40 * XLM).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    assert_eq!(client.policy().daily_budget, 100 * XLM);
    let _ = (agent, m2);
}

// 12. Non-agent pay -> gagal auth.
#[test]
fn test_non_agent_cannot_pay() {
    let (env, contract_id, _token, owner, agent, m1, m2) = strict_setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    // Setup policy sebagai owner via mock auth.
    env.mock_auths(&[
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "set_agent",
                args: (agent.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "set_policy",
                args: (100 * XLM, 40 * XLM).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "add_merchant",
                args: (m1.clone(), Symbol::new(&env, "api"), 50 * XLM).into_val(&env),
                sub_invokes: &[],
            },
        },
    ]);
    client.set_agent(&agent);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    client.add_merchant(&m1, &Symbol::new(&env, "api"), &(50 * XLM));
    // Tidak ada mock auth untuk agent+pay -> pay gagal auth.
    assert!(client.try_pay(&m1, &(1 * XLM), &memo(&env)).is_err());
    assert_eq!(client.spent_today(), 0);
    let _ = m2;
}

// 13. Owner rotate_agent: agen lama tidak bisa pay, agen baru bisa.
//     Diuji di strict env: setelah rotasi, mock auth agen LAMA untuk pay
//     tidak lagi memenuhi require_auth (kontrak meminta agen BARU).
#[test]
fn test_rotate_agent() {
    let (env, contract_id, token, owner, agent, m1, m2) = strict_setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    let token_client = TokenClient::new(&env, &token);
    let new_agent = Address::generate(&env);
    env.mock_auths(&[
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "set_agent",
                args: (agent.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "set_policy",
                args: (100 * XLM, 40 * XLM).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "add_merchant",
                args: (m1.clone(), Symbol::new(&env, "api"), 50 * XLM).into_val(&env),
                sub_invokes: &[],
            },
        },
        MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &contract_id,
                fn_name: "rotate_agent",
                args: (new_agent.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        },
    ]);
    client.set_agent(&agent);
    client.set_policy(&(100 * XLM), &(40 * XLM));
    client.add_merchant(&m1, &Symbol::new(&env, "api"), &(50 * XLM));
    client.rotate_agent(&new_agent);
    assert_eq!(client.policy().agent, Some(new_agent.clone()));
    // Auth agen LAMA untuk pay tidak lagi diterima setelah rotasi.
    env.mock_auths(&[MockAuth {
        address: &agent,
        invoke: &MockAuthInvoke {
            contract: &contract_id,
            fn_name: "pay",
            args: (m1.clone(), 5 * XLM, memo(&env)).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    assert!(client.try_pay(&m1, &(5 * XLM), &memo(&env)).is_err());
    assert_eq!(client.spent_today(), 0);
    // Auth agen BARU untuk pay diterima.
    env.mock_auths(&[MockAuth {
        address: &new_agent,
        invoke: &MockAuthInvoke {
            contract: &contract_id,
            fn_name: "pay",
            args: (m1.clone(), 5 * XLM, memo(&env)).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    client.pay(&m1, &(5 * XLM), &memo(&env));
    assert_eq!(token_client.balance(&m1), 5 * XLM);
    let _ = m2;
}

// 14. Owner withdraw: dana kembali ke owner; agen tidak bisa withdraw.
#[test]
fn test_withdraw_owner_only() {
    let (env, contract_id, token, owner, agent, m1, m2) = strict_setup();
    let client = SpendGuardClient::new(&env, &contract_id);
    let token_client = TokenClient::new(&env, &token);
    // Agen mencoba withdraw: mock auth agen tidak cocok dengan
    // require_auth owner -> gagal.
    env.mock_auths(&[MockAuth {
        address: &agent,
        invoke: &MockAuthInvoke {
            contract: &contract_id,
            fn_name: "withdraw",
            args: (25 * XLM,).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    assert!(client.try_withdraw(&(25 * XLM)).is_err());
    // Owner withdraw dengan mock auth yang benar: dana kembali ke owner.
    env.mock_auths(&[MockAuth {
        address: &owner,
        invoke: &MockAuthInvoke {
            contract: &contract_id,
            fn_name: "withdraw",
            args: (25 * XLM,).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    let before_owner = token_client.balance(&owner);
    let before_contract = token_client.balance(&contract_id);
    client.withdraw(&(25 * XLM));
    assert_eq!(token_client.balance(&owner), before_owner + 25 * XLM);
    assert_eq!(
        token_client.balance(&contract_id),
        before_contract - 25 * XLM
    );
    let _ = (m1, m2);
}

// 15. Invariant: urutan pay acak — SpentToday tidak pernah > budget,
//     total keluar kontrak == total event pay, saldo tidak negatif.
#[test]
fn test_invariant_random_order_pays() {
    let (env, contract_id, token, _owner, agent, m1, m2) = setup();
    configure(&env, &contract_id, &agent, &m1, &m2);
    let client = SpendGuardClient::new(&env, &contract_id);
    let token_client = TokenClient::new(&env, &token);
    let start_balance = token_client.balance(&contract_id);
    // Urutan pseudo-acak deterministik (LCG) atas merchant+amount.
    let mut seed: u64 = 12345;
    let mut total_paid: i128 = 0;
    let mut pay_events: i128 = 0;
    let mut attempts = 0;
    for _ in 0..60 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let merchant = if seed % 2 == 0 { &m1 } else { &m2 };
        let amount = (((seed % 17) + 1) as i128) * XLM; // 1..17 XLM
        attempts += 1;
        match client.try_pay(merchant, &amount, &memo(&env)) {
            Ok(Ok(())) => {
                total_paid += amount;
                pay_events += 1;
            }
            Err(Ok(_)) => {
                // reject yang diharapkan (cap/budget); dana tidak bergerak
            }
            Err(Err(_)) => panic!("unexpected host error on pay"),
            Ok(Err(_)) => panic!("unexpected conversion error on pay"),
        }
        assert!(client.spent_today() <= 100 * XLM);
        assert!(client.merchant(&m1).unwrap().spent_today <= 50 * XLM);
        assert!(client.merchant(&m2).unwrap().spent_today <= 30 * XLM);
    }
    assert!(attempts == 60);
    assert!(pay_events > 0);
    assert_eq!(
        token_client.balance(&contract_id),
        start_balance - total_paid
    );
    assert_eq!(client.spent_today(), total_paid);
    // Event pay terbit pada pembayaran sukses: majukan hari (reset budget),
    // lakukan satu pay, lalu cek event dari invokasi tersebut.
    env.ledger().set_timestamp(T0 + 86_400 + 1);
    client.pay(&m1, &(5 * XLM), &memo(&env));
    let events = env.events().all().filter_by_contract(&contract_id);
    assert_eq!(events.events().len(), 1);
    let ev = events.events().last().unwrap();
    let ContractEventBody::V0(v0) = &ev.body;
    assert_eq!(v0.topics.len(), 2);
    assert_eq!(
        v0.topics[0],
        ScVal::Symbol("pay".try_into().unwrap())
    );
}
