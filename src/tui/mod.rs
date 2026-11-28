mod theme;
mod view;
mod widgets;

use crate::estimate::{self, Estimate, Mode, Settings, Subagents};
use crate::model::DAY_MS;
use crate::pricing::SIZES;
use crate::scan::{self, Loaded, Roots, Timeline};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::io;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

const PERIODS: [Option<u32>; 4] = [Some(7), Some(30), Some(90), None];
const IDLE_STEPS: [u32; 7] = [1, 2, 5, 10, 15, 30, 60];

pub struct Options {
    pub roots: Roots,
    pub project: Option<String>,
    pub days: u32,
    pub idle_min: u32,
    pub size: &'static str,
    pub now_ms: i64,
    pub cache: bool,
    pub subagents: Subagents,
}

type Load = io::Result<Loaded>;

/// Dashboard state. Transcripts are read once per widest period seen; every key press after that
/// re-prices the in-memory timelines.
pub struct App {
    opts: Options,
    timelines: Vec<Timeline>,
    history_start_ms: Option<i64>,
    loaded_since: i64,
    loading: Option<(i64, Receiver<Load>)>,
    error: Option<String>,
    periods: Vec<Option<u32>>,
    period: usize,
    idle_steps: Vec<u32>,
    idle: usize,
    size: usize,
    mode: Mode,
    subagents: Subagents,
    scroll: usize,
    tick: usize,
    est: Estimate,
}

impl App {
    pub fn new(opts: Options) -> Self {
        let mut periods = PERIODS.to_vec();
        if !periods.contains(&Some(opts.days)) {
            periods.push(Some(opts.days));
            periods.sort_by_key(|p| p.unwrap_or(u32::MAX));
        }
        let mut idle_steps = IDLE_STEPS.to_vec();
        if !idle_steps.contains(&opts.idle_min) {
            idle_steps.push(opts.idle_min);
            idle_steps.sort_unstable();
        }
        let period = periods.iter().position(|p| *p == Some(opts.days)).unwrap_or(0);
        let idle = idle_steps.iter().position(|&i| i == opts.idle_min).unwrap_or(0);
        let size = SIZES.iter().position(|s| s.name == opts.size).unwrap_or(1);
        let est = estimate::compute(
            &[],
            &Settings {
                since_ms: opts.now_ms,
                now_ms: opts.now_ms,
                history_start_ms: None,
                idle_min: opts.idle_min,
                size: &SIZES[size],
                subagents: opts.subagents,
            },
        );
        let subagents = opts.subagents;
        let mut app = App {
            opts,
            timelines: Vec::new(),
            history_start_ms: None,
            loaded_since: i64::MAX,
            loading: None,
            error: None,
            periods,
            period,
            idle_steps,
            idle,
            size,
            mode: Mode::Active,
            subagents,
            scroll: 0,
            tick: 0,
            est,
        };
        app.ensure_loaded();
        app
    }

    fn since(&self) -> i64 {
        self.periods[self.period].map_or(0, |d| self.opts.now_ms - i64::from(d) * DAY_MS)
    }

    /// Starts a background scan if the selected period reaches past what's loaded.
    fn ensure_loaded(&mut self) {
        let want = self.since();
        if want >= self.loaded_since || self.loading.as_ref().is_some_and(|(s, _)| *s <= want) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (root, project, now, cache) =
            (self.opts.roots.clone(), self.opts.project.clone(), self.opts.now_ms, self.opts.cache);
        thread::spawn(move || tx.send(scan::load(&root, want, now, project.as_deref(), cache)));
        self.loading = Some((want, rx));
    }

    fn poll_loader(&mut self) {
        let Some((since, rx)) = &self.loading else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        let since = *since;
        self.loading = None;
        match result {
            Ok(loaded) => {
                self.timelines = loaded.timelines;
                self.history_start_ms = loaded.history_start_ms;
                self.loaded_since = since;
                self.recompute();
            }
            Err(e) => self.error = Some(format!("can't read {}: {e}", self.opts.roots.describe())),
        }
        self.ensure_loaded();
    }

    fn recompute(&mut self) {
        let settings = Settings {
            since_ms: self.since().max(self.loaded_since.min(self.opts.now_ms)),
            now_ms: self.opts.now_ms,
            history_start_ms: self.history_start_ms,
            idle_min: self.idle_steps[self.idle],
            size: &SIZES[self.size],
            subagents: self.subagents,
        };
        self.est = estimate::compute(&self.timelines, &settings);
        self.scroll = self.scroll.min(self.est.project_rows.len().saturating_sub(1));
    }

    /// Returns false when the user quits.
    fn on_key(&mut self, k: KeyEvent) -> bool {
        let step = |i: usize, len: usize, fwd: bool| {
            if fwd { (i + 1) % len } else { (i + len - 1) % len }
        };
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return false,
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return false,
            KeyCode::Left | KeyCode::Right => {
                self.period = step(self.period, self.periods.len(), k.code == KeyCode::Right);
                self.ensure_loaded();
            }
            KeyCode::Char(c @ '1'..='9') if usize::from(c as u8 - b'1') < self.periods.len() => {
                self.period = usize::from(c as u8 - b'1');
                self.ensure_loaded();
            }
            KeyCode::Char('s') => self.size = step(self.size, SIZES.len(), true),
            KeyCode::Char('S') => self.size = step(self.size, SIZES.len(), false),
            KeyCode::Char('+' | '=') => self.idle = (self.idle + 1).min(self.idle_steps.len() - 1),
            KeyCode::Char('-' | '_') => self.idle = self.idle.saturating_sub(1),
            KeyCode::Char('a') | KeyCode::Tab => {
                self.mode = if self.mode == Mode::Active { Mode::Wall } else { Mode::Active }
            }
            KeyCode::Char('v') => {
                self.subagents = if self.subagents == Subagents::Own { Subagents::Shared } else { Subagents::Own }
            }
            KeyCode::Down | KeyCode::Char('j') => self.scroll += 1,
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::PageDown => self.scroll += 10,
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => self.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => self.scroll = usize::MAX,
            _ => return true,
        }
        self.recompute();
        true
    }
}

pub fn run(mut app: App) -> io::Result<()> {
    ratatui::run(|terminal| {
        loop {
            terminal.draw(|f| view::draw(f, &app))?;
            app.poll_loader();
            if event::poll(Duration::from_millis(80))?
                && let Event::Key(k) = event::read()?
                && k.kind == KeyEventKind::Press
                && !app.on_key(k)
            {
                return Ok(());
            }
            app.tick = app.tick.wrapping_add(1);
        }
    })
}
