#![no_std]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, token, Address, Env, String, Symbol,
};

const DAY_SECONDS: u64 = 86_400;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MerchantPolicy {
    pub category: Symbol,
    pub cap_per_day: i128,
    pub spent_today: i128,
    pub day_start: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyView {
    pub owner: Address,
    pub agent: Option<Address>,
    pub token: Address,
    pub daily_budget: i128,
    pub per_tx_cap: i128,
    pub spent_today: i128,
    pub paused: bool,
    pub day_start: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemainingView {
    pub daily_remaining: i128,
    pub spent_today: i128,
    pub daily_budget: i128,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum SpendGuardError {
    Paused = 1,
    MerchantNotAllowed = 2,
    PerTxCapExceeded = 3,
    DailyBudgetExceeded = 4,
    MerchantCapExceeded = 5,
    InvalidAmount = 6,
    AgentNotSet = 7,
    NotAuthorized = 8,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    Owner,
    Agent,
    Token,
    DailyBudget,
    PerTxCap,
    DayStart,
    SpentToday,
    Merchant(Address),
    Paused,
}

fn day_is_over(env: &Env, day_start: u64) -> bool {
    env.ledger().timestamp() >= day_start.saturating_add(DAY_SECONDS)
}

/// Lazy daily reset of the global counters. Returns the effective spent today.
fn effective_spent_today(env: &Env) -> i128 {
    let day_start: u64 = env.storage().persistent().get(&DataKey::DayStart).unwrap_or(0);
    let spent: i128 = env.storage().persistent().get(&DataKey::SpentToday).unwrap_or(0);
    if day_is_over(env, day_start) {
        0
    } else {
        spent
    }
}

fn effective_merchant(env: &Env, merchant: &Address) -> Option<MerchantPolicy> {
    let mut policy: MerchantPolicy = env
        .storage()
        .persistent()
        .get(&DataKey::Merchant(merchant.clone()))?;
    if day_is_over(env, policy.day_start) {
        policy.spent_today = 0;
        policy.day_start = env.ledger().timestamp();
    }
    Some(policy)
}

#[contract]
pub struct SpendGuard;

#[contractimpl]
impl SpendGuard {
    pub fn __constructor(env: Env, owner: Address, token: Address) {
        owner.require_auth();
        env.storage().persistent().set(&DataKey::Owner, &owner);
        env.storage().persistent().set(&DataKey::Token, &token);
        env.storage().persistent().set(&DataKey::DailyBudget, &0i128);
        env.storage().persistent().set(&DataKey::PerTxCap, &0i128);
        env.storage().persistent().set(&DataKey::DayStart, &env.ledger().timestamp());
        env.storage().persistent().set(&DataKey::SpentToday, &0i128);
        env.storage().persistent().set(&DataKey::Paused, &false);
        env.events().publish((Symbol::new(&env, "init"),), (owner, token));
    }

    // ---- owner functions ----

    pub fn set_agent(env: Env, agent: Address) {
        Self::require_owner(&env);
        env.storage().persistent().set(&DataKey::Agent, &agent);
        env.events()
            .publish((Symbol::new(&env, "agent_set"),), agent);
    }

    pub fn rotate_agent(env: Env, new_agent: Address) {
        Self::require_owner(&env);
        env.storage().persistent().set(&DataKey::Agent, &new_agent);
        env.events()
            .publish((Symbol::new(&env, "agent_rotated"),), new_agent);
    }

    pub fn set_policy(env: Env, daily_budget: i128, per_tx_cap: i128) {
        Self::require_owner(&env);
        assert!(daily_budget >= 0, "daily_budget must be >= 0");
        assert!(per_tx_cap >= 0, "per_tx_cap must be >= 0");
        env.storage()
            .persistent()
            .set(&DataKey::DailyBudget, &daily_budget);
        env.storage()
            .persistent()
            .set(&DataKey::PerTxCap, &per_tx_cap);
        env.events().publish(
            (Symbol::new(&env, "policy_set"),),
            (daily_budget, per_tx_cap),
        );
    }

    pub fn add_merchant(env: Env, merchant: Address, category: Symbol, cap_per_day: i128) {
        Self::require_owner(&env);
        assert!(cap_per_day >= 0, "cap_per_day must be >= 0");
        let policy = MerchantPolicy {
            category: category.clone(),
            cap_per_day,
            spent_today: 0,
            day_start: env.ledger().timestamp(),
        };
        env.storage()
            .persistent()
            .set(&DataKey::Merchant(merchant.clone()), &policy);
        env.events().publish(
            (Symbol::new(&env, "merchant_added"),),
            (merchant, category, cap_per_day),
        );
    }

    pub fn remove_merchant(env: Env, merchant: Address) {
        Self::require_owner(&env);
        env.storage()
            .persistent()
            .remove(&DataKey::Merchant(merchant.clone()));
        env.events()
            .publish((Symbol::new(&env, "merchant_removed"),), merchant);
    }

    pub fn pause(env: Env) {
        Self::require_owner(&env);
        env.storage().persistent().set(&DataKey::Paused, &true);
        env.events().publish((Symbol::new(&env, "paused"),), ());
    }

    pub fn unpause(env: Env) {
        Self::require_owner(&env);
        env.storage().persistent().set(&DataKey::Paused, &false);
        env.events().publish((Symbol::new(&env, "unpaused"),), ());
    }

    pub fn withdraw(env: Env, amount: i128) -> Result<(), SpendGuardError> {
        Self::require_owner(&env);
        if amount <= 0 {
            return Err(SpendGuardError::InvalidAmount);
        }
        let owner: Address = env.storage().persistent().get(&DataKey::Owner).unwrap();
        let token: Address = env.storage().persistent().get(&DataKey::Token).unwrap();
        let client = token::Client::new(&env, &token);
        client.transfer(
            &env.current_contract_address(),
            &owner,
            &amount,
        );
        env.events()
            .publish((Symbol::new(&env, "withdraw"),), (owner, amount));
        Ok(())
    }

    // ---- agent function ----

    pub fn pay(
        env: Env,
        merchant: Address,
        amount: i128,
        memo: String,
    ) -> Result<(), SpendGuardError> {
        let agent: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Agent)
            .ok_or(SpendGuardError::AgentNotSet)?;
        agent.require_auth();

        if amount <= 0 {
            return Err(SpendGuardError::InvalidAmount);
        }

        let paused: bool = env.storage().persistent().get(&DataKey::Paused).unwrap_or(false);
        if paused {
            return Err(SpendGuardError::Paused);
        }

        let mut merchant_policy = match effective_merchant(&env, &merchant) {
            Some(p) => p,
            None => return Err(SpendGuardError::MerchantNotAllowed),
        };

        let per_tx_cap: i128 = env.storage().persistent().get(&DataKey::PerTxCap).unwrap_or(0);
        if amount > per_tx_cap {
            return Err(SpendGuardError::PerTxCapExceeded);
        }

        let daily_budget: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::DailyBudget)
            .unwrap_or(0);
        let spent_today = effective_spent_today(&env);
        if spent_today + amount > daily_budget {
            return Err(SpendGuardError::DailyBudgetExceeded);
        }

        if merchant_policy.spent_today + amount > merchant_policy.cap_per_day {
            return Err(SpendGuardError::MerchantCapExceeded);
        }

        let token: Address = env.storage().persistent().get(&DataKey::Token).unwrap();
        let client = token::Client::new(&env, &token);
        client.transfer(
            &env.current_contract_address(),
            &merchant,
            &amount,
        );

        // Persist updated counters (resetting the day if it rolled over).
        let now = env.ledger().timestamp();
        let day_start: u64 = env.storage().persistent().get(&DataKey::DayStart).unwrap_or(0);
        let (new_day_start, new_spent) = if day_is_over(&env, day_start) {
            (now, amount)
        } else {
            (day_start, spent_today + amount)
        };
        env.storage()
            .persistent()
            .set(&DataKey::DayStart, &new_day_start);
        env.storage()
            .persistent()
            .set(&DataKey::SpentToday, &new_spent);

        merchant_policy.spent_today += amount;
        // day_start already reflects a rollover if one happened
        // (effective_merchant resets it); otherwise it stays as stored.
        env.storage()
            .persistent()
            .set(&DataKey::Merchant(merchant.clone()), &merchant_policy);

        env.events().publish(
            (Symbol::new(&env, "pay"), merchant.clone()),
            (merchant, amount, memo, new_spent),
        );
        Ok(())
    }

    // ---- views ----

    pub fn policy(env: Env) -> PolicyView {
        PolicyView {
            owner: env.storage().persistent().get(&DataKey::Owner).unwrap(),
            agent: env.storage().persistent().get(&DataKey::Agent),
            token: env.storage().persistent().get(&DataKey::Token).unwrap(),
            daily_budget: env
                .storage()
                .persistent()
                .get(&DataKey::DailyBudget)
                .unwrap_or(0),
            per_tx_cap: env.storage().persistent().get(&DataKey::PerTxCap).unwrap_or(0),
            spent_today: effective_spent_today(&env),
            paused: env.storage().persistent().get(&DataKey::Paused).unwrap_or(false),
            day_start: env.storage().persistent().get(&DataKey::DayStart).unwrap_or(0),
        }
    }

    pub fn spent_today(env: Env) -> i128 {
        effective_spent_today(&env)
    }

    pub fn merchant(env: Env, addr: Address) -> Option<MerchantPolicy> {
        effective_merchant(&env, &addr)
    }

    pub fn remaining(env: Env) -> RemainingView {
        let daily_budget: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::DailyBudget)
            .unwrap_or(0);
        let spent = effective_spent_today(&env);
        RemainingView {
            // Clamp at 0: the owner may lower the budget below what was
            // already spent today; a negative "remaining" is meaningless.
            daily_remaining: (daily_budget - spent).max(0),
            spent_today: spent,
            daily_budget,
        }
    }

    // ---- helpers ----

    fn require_owner(env: &Env) {
        let owner: Address = env.storage().persistent().get(&DataKey::Owner).unwrap();
        owner.require_auth();
    }
}

#[cfg(test)]
mod test;
