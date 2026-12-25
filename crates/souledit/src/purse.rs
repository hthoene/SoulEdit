//! The inventories of players as purses of their edits.
//!
//! Items are taken in one task on the player's owner, so nobody else reaches into the inventory in
//! between. What goes back to a player is noted until it is handed over: if they have left or died or
//! the plugin stops, it goes into their session file, and they get it when they are back. A dead
//! player gets nothing, because the respawn begins with an empty inventory.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use souledit_commands::permissions::UNPAID;
use souledit_commands::session::{Sender, Session, Slot};
use souledit_commands::settings;
use souledit_core::common::state::{StateId, StateTable};
use souledit_core::engine::{Answer, Charge, Items, Payment, Purse, Terms};
use souledit_core::history::{Gains, Paid, Payer, Replay, Settlement};
use souledit_core::prices::{Item, Prices};
use soulkit::command::caller::Caller as _;
use soulkit_server::sdk::abi::{block_state, game_mode, item_stack};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{EntityMut, Key, item_type, registry_entries, scheduler, warn};
use soulkit_server::trouble;

use crate::server::{Place, Running, Server, Shared};

/// The slots that pay: those of the hotbar, then the rest of the inventory.
const SLOTS: [(&str, usize); 2] = [("hotbar", 9), ("inventory", 27)];
/// Price lists kept at the same time: that of the settings and those with which edits were paid
/// before somebody changed them.
const MOST_LISTS: usize = 4;

/// How a player pays for an edit.
#[derive(Clone, Debug)]
pub struct Paying {
    player: Uuid,
    settings: settings::Inventory,
}

/// The price lists in use, the latest one last.
#[derive(Debug, Default)]
pub struct PriceLists(Mutex<Vec<PriceList>>);

#[derive(Debug)]
struct PriceList {
    table: Arc<StateTable>,
    free: Vec<String>,
    never: Vec<String>,
    prices: Arc<Prices>,
}

/// Items on their way back to players.
#[derive(Debug, Default)]
pub struct Returns {
    parcels: Mutex<Parcels>,
    /// Held while a parcel goes into a session file.
    storing: Mutex<()>,
}

#[derive(Debug, Default)]
struct Parcels {
    next: u64,
    /// Whoever takes one out hands it over.
    waiting: HashMap<u64, Parcel>,
}

#[derive(Debug)]
struct Parcel {
    player: Uuid,
    /// The names of the items.
    items: Vec<(String, u64)>,
    /// Whether what does not fit drops. Otherwise it is gone.
    drops: bool,
    /// Whether it could not be handed over although the player was alive. Then it waits for their
    /// next join, not to be tried again and again.
    has_failed: bool,
}

/// Hands a parcel over or, if it still waits when this is dropped, puts it into the session file.
struct Delivery {
    shared: Arc<Shared>,
    number: u64,
}

/// The inventory of a player for one edit.
#[derive(Debug)]
struct Inventory {
    shared: Arc<Shared>,
    player: Uuid,
    /// Who gets the items of the blocks it removes.
    earner: Uuid,
    /// Whether these drop where they do not fit.
    drops: bool,
    prices: Arc<Prices>,
    question: Arc<Mutex<Option<Question>>>,
    /// Only for a rehearsal, which takes nothing: what it would have taken so far.
    rehearsed: Option<Arc<Mutex<BTreeMap<Item, u64>>>>,
}

#[derive(Debug)]
struct Question {
    wanted: Items,
    answer: Answer,
}

/// Answers "nothing" if the task never runs, because the player has left.
struct Asked(Arc<Mutex<Option<Question>>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a plain assignment or a move of one entry.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PriceLists {
    /// The prices for these blocks. Takes a few milliseconds if they are not known yet.
    fn get(&self, table: &Arc<StateTable>, free: &[String], never: &[String]) -> Arc<Prices> {
        let mut lists = lock(&self.0);
        let is_it = |list: &PriceList| {
            Arc::ptr_eq(&list.table, table) && list.free == free && list.never == never
        };
        if let Some(at) = lists.iter().position(is_it) {
            let list = lists.remove(at);
            let prices = Arc::clone(&list.prices);
            lists.push(list);
            return prices;
        }
        let items = placing(table).unwrap_or_else(|error| {
            trouble::note("reading the items", &error);
            warn!("Nobody can pay for blocks, because the items cannot be read: {error}");
            Vec::new()
        });
        let items = items.iter().map(|(name, state)| (&**name, *state));
        let prices = Arc::new(Prices::new(table, items, free, never));
        lists.retain(|list| Arc::ptr_eq(&list.table, table));
        if lists.len() >= MOST_LISTS {
            lists.remove(0);
        }
        lists.push(PriceList {
            table: Arc::clone(table),
            free: free.to_vec(),
            never: never.to_vec(),
            prices: Arc::clone(&prices),
        });
        prices
    }
}

/// All items that place a block, with a state of it.
fn placing(table: &StateTable) -> Result<Vec<(String, StateId)>> {
    let mut items = Vec::new();
    for name in registry_entries("minecraft:item")? {
        let state = item_type(Key::of(&name)?)?.block_state;
        let state = StateId::new(state).filter(|_| state != block_state::NONE);
        if let Some(state) = state.filter(|&state| table.block_of(state).is_some()) {
            items.push((name, state));
        }
    }
    Ok(items)
}

impl<P: Place> Server<P> {
    /// How the sender pays for edits; `None` if they do not.
    pub fn pays(&self) -> Option<Paying> {
        let settings = &self.shared.state.settings().inventory;
        let Sender::Player(player) = self.sender else {
            return None;
        };
        if !settings.enable || self.may(UNPAID) {
            return None;
        }
        let player = Uuid::from_u128(player);
        let is_creative = || {
            Player::new(player)
                .info()
                .is_ok_and(|info| info.game_mode == game_mode::CREATIVE)
        };
        if settings.free_in_creative && is_creative() {
            return None;
        }
        Some(Paying {
            player,
            settings: settings.clone(),
        })
    }
}

impl Paying {
    fn payer(self, running: &Running) -> Payer {
        let states = running.tables().states;
        let settings = &self.settings;
        Payer {
            player: self.player.to_u128(),
            prices: running.prices.get(&states, &settings.free, &settings.never),
            earns: settings.give_back,
        }
    }

    /// The payment of an edit that is only rehearsed: it looks what is there and takes nothing.
    pub fn rehearsal(self, shared: &Arc<Shared>, running: &Running, drops: bool) -> Payment {
        let (settlement, _) = self.settlement(running, drops);
        let player = settlement.earner;
        let mut purse = Inventory::new(shared, player, &settlement, false);
        purse.rehearsed = Some(Arc::default());
        Payment {
            terms: settlement.terms,
            purse: Box::new(purse),
        }
    }

    /// The payment of an edit, and what the history notes about it. If its blocks drop, nobody gets
    /// them a second time.
    pub fn edit(self, shared: &Arc<Shared>, running: &Running, drops: bool) -> (Payment, Paid) {
        let (settlement, paid) = self.settlement(running, drops);
        let player = settlement.earner;
        (Inventory::payment(shared, player, settlement, false), paid)
    }

    fn settlement(self, running: &Running, drops: bool) -> (Settlement, Paid) {
        let payer = self.payer(running);
        let paid = Paid {
            payer: payer.player,
            charges: true,
            gains: match (drops, payer.earns) {
                (true, _) => Gains::Dropped,
                (false, true) => Gains::Given,
                (false, false) => Gains::Nothing,
            },
            free: payer.prices.free().to_vec(),
        };
        let terms = Terms {
            prices: payer.prices,
            charge: Charge::Everything,
            earns: paid.gains == Gains::Given,
            keeps_data: false,
        };
        let settlement = Settlement {
            terms,
            earner: payer.player,
        };
        (settlement, paid)
    }
}

/// The payment of an undo or redo that `sender` has asked for. Touches files.
pub fn replay(
    shared: &Arc<Shared>,
    running: &Running,
    pays: Option<Paying>,
    replay: &Replay,
) -> Result<Option<Payment>, souledit_core::history::HistoryError> {
    let states = running.tables().states;
    let now = pays.map(|pays| pays.payer(running));
    // Whoever takes nothing neither is asked, so it does not matter who that is.
    let player = now.as_ref().map_or(0, |now| now.player);
    let is_undo = !replay.is_redo();
    let settlement = replay.settle(now, |free| running.prices.get(&states, free, &[]))?;
    Ok(settlement.map(|settlement| Inventory::payment(shared, player, settlement, is_undo)))
}

impl Inventory {
    fn payment(shared: &Arc<Shared>, player: u128, settlement: Settlement, drops: bool) -> Payment {
        let purse = Self::new(shared, player, &settlement, drops);
        Payment {
            terms: settlement.terms,
            purse: Box::new(purse),
        }
    }

    fn new(shared: &Arc<Shared>, player: u128, settlement: &Settlement, drops: bool) -> Self {
        Self {
            shared: Arc::clone(shared),
            player: Uuid::from_u128(player),
            earner: Uuid::from_u128(settlement.earner),
            drops,
            prices: Arc::clone(&settlement.terms.prices),
            question: Arc::default(),
            rehearsed: None,
        }
    }

    fn give(&self, player: Uuid, items: &Items, drops: bool) {
        let name = |&(item, count): &(_, u64)| (self.prices.name(item).to_string(), count);
        let items = items.iter().map(name).collect();
        give(
            &self.shared,
            Parcel {
                player,
                items,
                drops,
                has_failed: false,
            },
        );
    }
}

impl Purse for Inventory {
    fn ask(&mut self, wanted: &Items, answer: Answer) {
        let wanted = wanted.clone();
        *lock(&self.question) = Some(Question { wanted, answer });
        let asked = Asked(Arc::clone(&self.question));
        let (player, prices) = (self.player, Arc::clone(&self.prices));
        let rehearsed = self.rehearsed.clone();
        // Fails only when the player has left, and then the closure is dropped.
        let _ = scheduler::owner_of_entity(player).and_then(|owner| {
            scheduler::run_on(owner, 0, move |ctx| {
                let question = lock(&asked.0).take();
                if let Some(Question { wanted, answer }) = question {
                    answer.taken(match rehearsed {
                        Some(before) => look(ctx, player, &prices, &wanted, &before),
                        None => take(ctx, player, &prices, &wanted),
                    });
                }
                Ok(())
            })
        });
    }

    fn revoke(&mut self) {
        // Dropped, it answers that nothing was taken. If the task has it already, that one answers.
        let question = lock(&self.question).take();
        drop(question);
    }

    fn settle(self: Box<Self>, back: Items, earned: Items) {
        if self.rehearsed.is_some() {
            return;
        }
        self.give(self.player, &back, true);
        self.give(self.earner, &earned, self.drops);
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let question = lock(&self.0).take();
        drop(question);
    }
}

/// The names of the slots that pay.
fn slots() -> impl Iterator<Item = String> {
    let part = |(name, count)| (0..count).map(move |at| format!("{name}.{at}"));
    SLOTS.into_iter().flat_map(part)
}

/// Takes as many of the items as the player has and answers how many. Only items as they are when
/// they are new count, not renamed or filled ones.
fn take(ctx: &Ctx<'_>, player: Uuid, prices: &Prices, wanted: &Items) -> Items {
    let mut taken = Vec::new();
    let body = ctx.player(player);
    for &(item, count) in wanted {
        let mut left = count;
        let result = take_one(&body, prices.name(item), &mut left);
        if let Err(error) = result {
            trouble::note("taking items", &error);
            warn!("The items of a player cannot be taken: {error}");
        }
        taken.push((item, count - left));
    }
    taken
}

/// The answer that [`take`] would give, if what was taken `before` were gone already.
fn look(
    ctx: &Ctx<'_>,
    player: Uuid,
    prices: &Prices,
    wanted: &Items,
    before: &Mutex<BTreeMap<Item, u64>>,
) -> Items {
    let body = ctx.player(player);
    let mut before = lock(before);
    let answer = |&(item, count): &(Item, u64)| {
        let there = count_one(&body, prices.name(item)).unwrap_or(0);
        let gone = before.entry(item).or_default();
        let part = count.min(there.saturating_sub(*gone));
        *gone += part;
        (item, part)
    };
    wanted.iter().map(answer).collect()
}

/// How many of one kind of item there are to pay with.
fn count_one(body: &EntityMut<'_>, name: &str) -> Result<u64> {
    let plain = ItemStack::of(name, 1)?;
    let mut count = 0;
    for slot in slots() {
        let stack = body.slot(&slot)?;
        if !stack.is_empty() && stack.same(&plain)? {
            count += u64::from(stack.count()?);
        }
    }
    Ok(count)
}

/// Takes one kind of item and reduces `left` by what is taken.
fn take_one(body: &EntityMut<'_>, name: &str, left: &mut u64) -> Result<()> {
    let plain = ItemStack::of(name, 1)?;
    for slot in slots() {
        if *left == 0 {
            break;
        }
        let stack = body.slot(&slot)?;
        if stack.is_empty() || !stack.same(&plain)? {
            continue;
        }
        let count = stack.count()?;
        let part = u32::try_from(*left).unwrap_or(u32::MAX).min(count);
        if part == count {
            body.set_slot(&slot, &ItemStack::from_handle(item_stack::EMPTY))?;
        } else {
            stack.set_count(count - part)?;
            body.set_slot(&slot, &stack)?;
        }
        *left -= u64::from(part);
    }
    Ok(())
}

/// Puts items where there is room and reduces `left` by what fits.
fn put(body: &EntityMut<'_>, name: &str, left: &mut u64) -> Result<()> {
    let plain = ItemStack::of(name, 1)?;
    let most = item_type(plain.kind()?)?.max_stack_size.max(1);
    // First onto stacks there are, then into empty slots.
    for empty in [false, true] {
        for slot in slots() {
            if *left == 0 {
                return Ok(());
            }
            let stack = body.slot(&slot)?;
            let count = if stack.is_empty() { 0 } else { stack.count()? };
            if stack.is_empty() != empty || !empty && !stack.same(&plain)? || count >= most {
                continue;
            }
            let part = u32::try_from(*left).unwrap_or(u32::MAX).min(most - count);
            plain.set_count(count + part)?;
            body.set_slot(&slot, &plain)?;
            *left -= u64::from(part);
        }
    }
    Ok(())
}

/// Sends items to a player.
fn give(shared: &Arc<Shared>, parcel: Parcel) {
    if parcel.items.is_empty() {
        return;
    }
    let player = parcel.player;
    let number = {
        let mut parcels = lock(&shared.returns.parcels);
        parcels.next += 1;
        let number = parcels.next;
        parcels.waiting.insert(number, parcel);
        number
    };
    let delivery = Delivery {
        shared: Arc::clone(shared),
        number,
    };
    deliver(delivery, player);
}

fn deliver(delivery: Delivery, player: Uuid) {
    // Fails only when the player has left, and then the closure is dropped.
    let _ = scheduler::owner_of_entity(player).and_then(|owner| {
        scheduler::run_on(owner, 0, move |ctx| {
            delivery.hand_over(ctx);
            Ok(())
        })
    });
}

/// Hands over what a player is owed if they are alive. Otherwise their respawn does it.
pub fn look_after(shared: &Arc<Shared>, player: Uuid) {
    let shared = Arc::clone(shared);
    // If they have left, their next join does it.
    let _ = scheduler::owner_of_entity(player).and_then(|owner| {
        scheduler::run_on(owner, 0, move |ctx| {
            if !is_alive(ctx, player) {
                return Ok(());
            }
            // What came as far as it fits while they were dead.
            for number in shared.returns.of(player) {
                let shared = Arc::clone(&shared);
                Delivery { shared, number }.hand_over(ctx);
            }
            let slot = shared.state.sessions.get(Sender::Player(player.to_u128()));
            if slot.is_ready() && slot.with(Session::is_owed) {
                scheduler::run_async(move || {
                    if let Err(error) = Returns::hand_out(&shared, &slot) {
                        trouble::note("reading or saving a session file", &error);
                        warn!("Items that a player gets back stay in their session file: {error}");
                    }
                })?;
            }
            Ok(())
        })
    });
}

fn is_alive(ctx: &Ctx<'_>, player: Uuid) -> bool {
    ctx.player(player).health().is_ok_and(|health| health > 0.0)
}

impl Returns {
    fn take(&self, number: u64) -> Option<Parcel> {
        lock(&self.parcels).waiting.remove(&number)
    }

    /// Drops what comes to a player who leaves only as far as it fits.
    pub fn forget(&self, player: Uuid) {
        let stays = |parcel: &mut Parcel| parcel.drops || !parcel.is_for(player);
        let waiting = &mut lock(&self.parcels).waiting;
        waiting.retain(|_, parcel| stays(parcel));
    }

    /// The parcels of a player that wait.
    fn of(&self, player: Uuid) -> Vec<u64> {
        let parcels = lock(&self.parcels);
        let own = parcels.waiting.iter().filter(|(_, p)| p.is_for(player));
        own.map(|(&number, _)| number).collect()
    }

    /// Puts a parcel into the session file. What only comes as far as it fits is gone.
    fn store(shared: &Shared, parcel: Parcel) {
        if !parcel.drops {
            return;
        }
        let sessions = &shared.state.sessions;
        let slot = sessions.get(Sender::Player(parcel.player.to_u128()));
        let loaded = shared.state.load_session(&slot, SystemTime::now());
        slot.change(|session| session.owe(parcel.items));
        if let Err(error) = loaded.and_then(|()| sessions.save(&slot)) {
            trouble::note("saving a session file", &error);
            warn!("Items that a player gets back are not in the session file yet: {error}");
        }
    }

    /// Puts everything that is not handed over into the session files, when the plugin stops.
    pub fn stop(shared: &Shared) {
        let _storing = lock(&shared.returns.storing);
        let waiting = std::mem::take(&mut lock(&shared.returns.parcels).waiting);
        for parcel in waiting.into_values() {
            Self::store(shared, parcel);
        }
    }

    /// Hands over what a player is owed. The session has been read. Touches files.
    pub fn hand_out(shared: &Arc<Shared>, slot: &Slot) -> std::io::Result<()> {
        let Sender::Player(player) = slot.sender() else {
            return Ok(());
        };
        let items = shared.state.sessions.take_owed(slot)?;
        let parcel = Parcel {
            player: Uuid::from_u128(player),
            items: items.into_iter().collect(),
            drops: true,
            has_failed: false,
        };
        give(shared, parcel);
        Ok(())
    }
}

impl Parcel {
    fn is_for(&self, player: Uuid) -> bool {
        self.player.to_u128() == player.to_u128()
    }
}

impl Delivery {
    fn hand_over(&self, ctx: &Ctx<'_>) {
        let Some(mut parcel) = self.shared.returns.take(self.number) else {
            return;
        };
        if !is_alive(ctx, parcel.player) {
            // Whoever is dead has no inventory that lasts.
            self.put_back(parcel);
            return;
        }
        let body = ctx.player(parcel.player);
        for (name, left) in &mut parcel.items {
            let mut result = put(&body, name, left);
            if parcel.drops {
                result = result.and_then(|()| {
                    // The rest drops at the player's feet.
                    while *left > 0 {
                        let part = u32::try_from(*left).unwrap_or(u32::MAX).min(64);
                        body.give(&ItemStack::of(name, part)?)?;
                        *left -= u64::from(part);
                    }
                    Ok(())
                });
            }
            if let Err(error) = result {
                trouble::note("giving items back", &error);
                warn!("{left} {name} cannot be given back to a player yet: {error}");
            }
        }
        parcel.items.retain(|(_, left)| *left > 0);
        if parcel.drops && !parcel.items.is_empty() {
            parcel.has_failed = true;
            self.put_back(parcel);
        }
    }

    /// Lets a parcel wait again, so that it goes into the session file unless it only comes as far
    /// as it fits.
    fn put_back(&self, parcel: Parcel) {
        let mut parcels = lock(&self.shared.returns.parcels);
        parcels.waiting.insert(self.number, parcel);
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        let (shared, number) = (Arc::clone(&self.shared), self.number);
        let (player, drops) = match lock(&shared.returns.parcels).waiting.get(&number) {
            Some(parcel) => (parcel.player, parcel.drops),
            None => return,
        };
        // What does not drop waits for the respawn of somebody who is there.
        if !drops && Player::new(player).info().is_ok() {
            return;
        }
        // Fails only when the plugin stops, which stores it.
        let _ = scheduler::run_async(move || {
            let _storing = lock(&shared.returns.storing);
            if let Some(parcel) = shared.returns.take(number) {
                let has_failed = parcel.has_failed;
                Returns::store(&shared, parcel);
                if Player::new(player).info().is_err() {
                    // Their session need not stay in memory.
                    let sessions = &shared.state.sessions;
                    sessions.quit(Sender::Player(player.to_u128()));
                    shared.saving.ask();
                } else if !has_failed {
                    // They may have respawned or come back meanwhile.
                    look_after(&shared, player);
                }
            }
        });
    }
}
