use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::app::{App, Core, ResumeMode};
use crate::state::{Node, NodeKind};
use crate::{Context, Decision, Dial, Error, Result, Screen, wrap};

/// More screens than this are forgotten, oldest first, so a customer who loops can't grow a
/// session without end.
const MAX_HISTORY: usize = 32;

const MAX_ACTIONS_IN_A_ROW: usize = 16;

/// Where a customer is, saved after each request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Session {
    pub(crate) screen: String,
    pub(crate) record_id: String,
    pub(crate) history: Vec<String>,
    pub(crate) spots: HashMap<String, Spot>,
    pub(crate) locale: Option<String>,
}

/// The page of a list, and the part of a long text, that a screen was left on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Spot {
    pub(crate) page: usize,
    pub(crate) last_page: usize,
    pub(crate) part: usize,
    pub(crate) last_part: usize,
}

/// What is saved under a provider's session ID.
#[derive(Debug, Serialize, Deserialize)]
enum Entry {
    Session(Session),
    /// The customer dialed again and resumed the session saved under this ID.
    Resumed(String),
}

/// A session, and the ID it is saved under.
struct Found {
    id: String,
    session: Session,
}

enum Step {
    /// Show the first screen of a new session.
    Start,
    /// Show the last screen of a session again.
    Show(Found),
    /// Use the answer on the last screen of a session.
    Answer(Found),
    /// Ask whether to resume a session.
    Ask(Found),
}

pub(crate) struct Shown {
    pub(crate) screen: Screen,
    pub(crate) name: String,
}

impl App {
    pub(crate) async fn run(&self, dial: &Dial) -> Result<Shown> {
        if dial.session_id.is_empty() {
            return Err("the session ID is empty".into());
        }

        if dial.phone.is_empty() {
            return Err("the phone number is empty".into());
        }

        match self.step(dial).await? {
            Step::Start => self.start(dial).await,
            Step::Ask(found) => self.ask(dial, found).await,
            Step::Show(found) => {
                let name = found.session.screen.clone();
                let ctx = self.context(dial, found.session);

                self.show(ctx, found.id, name).await
            }
            Step::Answer(found) => {
                let ctx = self.context(dial, found.session);
                let name = self.answer(&ctx).await?;

                self.show(ctx, found.id, name).await
            }
        }
    }

    async fn step(&self, dial: &Dial) -> Result<Step> {
        let opens = dial.starts == Some(true);

        // Checked first, because a provider that reuses session IDs asks under the ID of the old session.
        if !opens && let Some(yes) = self.asked(dial).await? {
            return Ok(match self.dropped(dial).await? {
                Some(found) if yes.decide(&dial.input) => Step::Show(found),
                _ => Step::Start,
            });
        }

        // A provider that reuses session IDs says when a session is new. Its old one may still be saved.
        if !opens && let Some(found) = self.find(&dial.session_id).await? {
            return Ok(Step::Answer(found));
        }

        let Some(resume) = &self.core.resume else {
            return Ok(Step::Start);
        };

        Ok(match (self.dropped(dial).await?, &resume.mode) {
            (None, _) => Step::Start,
            (Some(found), ResumeMode::Continue) => Step::Show(found),
            (Some(found), ResumeMode::Confirm { .. }) => Step::Ask(found),
        })
    }

    /// The answer that means yes, when the last screen asked whether to resume. It only asks once.
    async fn asked(&self, dial: &Dial) -> Result<Option<&dyn Decision>> {
        let Some(ResumeMode::Confirm { yes, .. }) = self.core.resume.as_ref().map(|resume| &resume.mode) else {
            return Ok(None);
        };

        let key = asked_key(&dial.session_id);

        if self.core.store.get(&key).await?.is_none() {
            return Ok(None);
        }

        self.core.store.forget(&key).await?;

        Ok(Some(&**yes))
    }

    async fn find(&self, id: &str) -> Result<Option<Found>> {
        let session = match self.load(id).await? {
            Some(Entry::Session(session)) => Some((id.to_owned(), session)),
            Some(Entry::Resumed(original)) => match self.load(&original).await? {
                Some(Entry::Session(session)) => Some((original, session)),
                _ => None,
            },
            None => None,
        };

        // A deploy may have removed the screen the customer was on. They start again.
        Ok(session
            .filter(|(_, session)| self.core.nodes.contains_key(&session.screen))
            .map(|(id, session)| Found { id, session }))
    }

    /// The unfinished session of a customer whose call dropped.
    async fn dropped(&self, dial: &Dial) -> Result<Option<Found>> {
        let Some(id) = self.core.store.get(&dropped_key(&dial.phone)).await? else {
            return Ok(None);
        };

        match id.as_str() {
            Some(id) => self.find(id).await,
            None => Ok(None),
        }
    }

    async fn load(&self, id: &str) -> Result<Option<Entry>> {
        let Some(value) = self.core.store.get(&session_key(id)).await? else {
            return Ok(None);
        };

        Ok(serde_json::from_value(value)
            .inspect_err(|_| tracing::warn!("a saved USSD session could not be read, so the customer starts again"))
            .ok())
    }

    async fn start(&self, dial: &Dial) -> Result<Shown> {
        let session = Session { record_id: self.core.new_record_id(&dial.session_id), ..Session::default() };
        let ctx = self.context(dial, session);
        let name = self.resolve(&self.core.first, &ctx).await?;

        self.show(ctx, dial.session_id.clone(), name).await
    }

    async fn ask(&self, dial: &Dial, found: Found) -> Result<Shown> {
        let Some(ResumeMode::Confirm { screen, .. }) = self.core.resume.as_ref().map(|resume| &resume.mode) else {
            return Err("this app does not ask whether to resume".into());
        };

        let NodeKind::State(state) = &screen.kind else {
            return Err(format!("`{}` is not a screen", screen.name).into());
        };

        let ctx = self.context(dial, found.session);
        ctx.live().screen.clone_from(&screen.name);
        let message = state.render(ctx).await?.to_string().trim().to_owned();

        self.core.store.set(&asked_key(&dial.session_id), true.into(), self.core.session_ttl).await?;
        self.remember_dropped(&dial.phone, &found.id).await?;

        Ok(Shown { screen: Screen { message, ended: false }, name: screen.name.clone() })
    }

    /// Returns the name of the screen the answer leads to.
    async fn answer(&self, ctx: &Context) -> Result<String> {
        let input = ctx.input();
        let current = ctx.live().screen.clone();
        let routes = self.core.routes(&current)?;

        let spot = ctx.live().spot().clone();

        if let Some(truncate) = &routes.truncate
            && spot.part < spot.last_part
            && truncate.more.decide(input)
        {
            ctx.live().spot().part = spot.part + 1;

            return Ok(current);
        }

        if let Some(paginate) = &routes.paginate {
            let page = if spot.page < spot.last_page && paginate.next.decide(input) {
                Some(spot.page + 1)
            } else if spot.page > 1 && paginate.previous.decide(input) {
                Some(spot.page - 1)
            } else {
                None
            };

            if let Some(page) = page {
                *ctx.live().spot() = Spot { page, last_page: spot.last_page, ..Spot::default() };

                return Ok(current);
            }
        }

        if let Some(back) = &routes.back
            && back.decision.decide(input)
            && let Some(previous) = self.pop_history(ctx)
        {
            if let Some(callback) = &back.callback {
                callback(ctx.clone()).await?;
            }

            return Ok(previous);
        }

        if let Some(rule) = routes.rules.iter().find(|rule| rule.decision.decide(input)) {
            if let Some(callback) = &rule.callback {
                callback(ctx.clone()).await?;
            }

            let next = self.resolve(&rule.to.name, ctx).await?;

            // An action may show the same screen again, which is not a move.
            if next != current {
                let mut live = ctx.live();
                live.session.spots.remove(&next);
                live.session.history.push(current);

                if live.session.history.len() > MAX_HISTORY {
                    live.session.history.remove(0);
                }
            }

            return Ok(next);
        }

        // A provider may send the last answer again, which has to show the last screen again.
        if routes.ends {
            return Ok(current);
        }

        Err(format!("no route on `{current}` matches the answer").into())
    }

    fn pop_history(&self, ctx: &Context) -> Option<String> {
        let mut live = ctx.live();

        // A deploy may have removed some of the screens.
        while let Some(previous) = live.session.history.pop() {
            if self.core.nodes.contains_key(&previous) {
                return Some(previous);
            }
        }

        None
    }

    /// Runs actions until one chooses a screen.
    async fn resolve(&self, name: &str, ctx: &Context) -> Result<String> {
        let mut name = name.to_owned();

        for _ in 0..MAX_ACTIONS_IN_A_ROW {
            let NodeKind::Action(action) = &self.core.node(&name)?.kind else {
                return Ok(name);
            };

            let next = action.execute(ctx.clone()).await?.0.name;

            if !self.core.nodes.contains_key(&next) {
                return Err(format!("`{name}` chose `{next}`, which is missing from its `opens`").into());
            }

            name = next;
        }

        Err(format!("`{name}` is one of more than {MAX_ACTIONS_IN_A_ROW} actions in a row, which looks like a loop")
            .into())
    }

    async fn show(&self, ctx: Context, id: String, name: String) -> Result<Shown> {
        let NodeKind::State(state) = &self.core.node(&name)?.kind else {
            return Err(format!("`{name}` is not a screen").into());
        };

        {
            let mut live = ctx.live();
            live.screen.clone_from(&name);
            live.session.screen.clone_from(&name);
        }

        let content = state.render(ctx.clone()).await?.to_string();
        let routes = self.core.routes(&name)?;

        let (message, session, has_more) = {
            let mut live = ctx.live();
            let mut has_more = false;
            let mut message = content.trim().to_owned();
            let spot = live.spot();

            if let Some(truncate) = &routes.truncate {
                (message, has_more) = cut(&message, truncate.limit, &truncate.ending, spot);
            }

            if routes.paginate.is_some() {
                has_more |= spot.page < spot.last_page;
            }

            (message, live.session.clone(), has_more)
        };

        let ended = routes.ends && !has_more;

        self.save(ctx.session_id(), &id, session).await?;

        if ended {
            self.forget_dropped(ctx.phone()).await?;
        } else {
            self.remember_dropped(ctx.phone(), &id).await?;
        }

        Ok(Shown { screen: Screen { message, ended }, name })
    }

    async fn save(&self, dialed_id: &str, id: &str, session: Session) -> Result<()> {
        let ttl = self.core.lifetime();

        if dialed_id != id {
            let link = serde_json::to_value(Entry::Resumed(id.to_owned()))?;
            self.core.store.set(&session_key(dialed_id), link, ttl).await?;
        }

        self.core.store.set(&session_key(id), serde_json::to_value(Entry::Session(session))?, ttl).await
    }

    async fn remember_dropped(&self, phone: &str, id: &str) -> Result<()> {
        let Some(resume) = &self.core.resume else {
            return Ok(());
        };

        self.core.store.set(&dropped_key(phone), id.into(), resume.within).await
    }

    pub(crate) async fn forget_dropped(&self, phone: &str) -> Result<()> {
        if self.core.resume.is_none() {
            return Ok(());
        }

        self.core.store.forget(&dropped_key(phone)).await
    }

    fn context(&self, dial: &Dial, session: Session) -> Context {
        if let Some(locale) = &session.locale {
            self.core.apply_locale(locale);
        }

        Context::new(Arc::clone(&self.core), dial.clone(), session)
    }
}

impl Core {
    fn node(&self, name: &str) -> Result<&Node> {
        self.nodes
            .get(name)
            .map(|known| &known.node)
            .ok_or_else(|| Error::from(format!("`{name}` is not part of this app")))
    }

    fn routes(&self, name: &str) -> Result<&crate::Routes> {
        self.nodes
            .get(name)
            .and_then(|known| known.routes.as_ref())
            .ok_or_else(|| Error::from(format!("`{name}` is not a screen of this app")))
    }
}

/// Returns the part of `text` the customer is on, and whether there is more after it.
fn cut(text: &str, limit: usize, ending: &str, spot: &mut Spot) -> (String, bool) {
    if wrap::size(text) <= limit {
        (spot.part, spot.last_part) = (1, 1);

        return (text.to_owned(), false);
    }

    let parts = wrap::parts(text, limit.saturating_sub(wrap::size(ending) + 1));
    spot.last_part = parts.len();
    spot.part = spot.part.clamp(1, parts.len());

    let part = &parts[spot.part - 1];

    if spot.part < spot.last_part {
        return (format!("{part}\n{ending}"), true);
    }

    (part.clone(), false)
}

fn session_key(id: &str) -> String {
    format!("ussd:at:{id}")
}

fn asked_key(id: &str) -> String {
    format!("ussd:asked:{id}")
}

fn dropped_key(phone: &str) -> String {
    format!("ussd:dropped:{phone}")
}
