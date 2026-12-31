//! The window: choose the controller, get ready, do what is lit, send the files.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::drawing::{self, ASKED, BACK, CARD, DIM, GOOD, TEXT, WRONG};
use crate::finder::{Finder, Source, Status};
use crate::model::{Model, Step};
use crate::recording::{self, Outcome, Recording, shown};
use crate::system::{self, Steam};

/// If nothing came from the controller for so long, the screen says what to do.
const QUIET: Duration = Duration::from_secs(12);

enum Screen {
    Choose,
    Prepare { model: Model, with_steam: bool },
    Record { recording: Recording, with_steam: bool, since: Instant },
    Done,
}

struct Recorder {
    demo: bool,
    screen: Screen,
    finder: Finder,
    /// The answer to "open the controller", while it is on its way.
    opening: Option<Receiver<Result<Source, String>>>,
    /// Why it could not begin.
    refusal: Option<String>,
    /// What the last recording says, in a line or two.
    summary: Option<String>,
    files: Vec<PathBuf>,
    focus: FocusHandle,
    born: Instant,
}

pub fn run(demo: bool) {
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(1280.0), px(860.0)), cx);
        let options = WindowOptions {
            // As large as it can be: without Steam the controller clicks, and the clicks should land here.
            window_bounds: Some(WindowBounds::Maximized(bounds)),
            window_min_size: Some(size(px(800.0), px(560.0))),
            titlebar: Some(TitlebarOptions { title: Some("Steam Controller Recorder".into()), ..Default::default() }),
            app_id: Some("steam-controller-recorder".into()),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Recorder::new(demo, window, cx)));
        cx.spawn(async move |_| {
            if let Err(error) = opened.await {
                // Without a window there is only the terminal to say it in.
                eprintln!("The window did not open: {error:#}");
                std::process::exit(1);
            }
        })
        .detach();
        cx.activate(true);
    });
}

impl Recorder {
    fn new(demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // On X11 a window does not begin as large as it was asked to, and can grow only once it is shown.
        if cfg!(target_os = "linux") {
            window.on_next_frame(|window, _| {
                if !window.is_maximized() {
                    window.zoom_window();
                }
            });
        }
        // A closed window must not cut the last line of the file.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = this.update(cx, |this, _| {
                if let Screen::Record { recording, .. } = &mut this.screen {
                    recording.stop_and_wait();
                }
            });
            true
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            demo,
            screen: Screen::Choose,
            finder: Finder::start(demo),
            opening: None,
            refusal: None,
            summary: None,
            files: Vec::new(),
            focus,
            born: Instant::now(),
        }
    }

    /// Thirty times a second: has the controller been opened, has the recording ended?
    fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some(answer) = self.opening.as_ref().and_then(|opening| opening.try_recv().ok()) {
            self.opening = None;
            self.begin(answer);
        }
        if let Screen::Record { recording, with_steam, .. } = &mut self.screen
            && let Some(outcome) = recording.outcome()
        {
            let with_steam = *with_steam;
            self.finish(outcome, with_steam);
        }
        cx.notify();
    }

    fn choose(&mut self, model: Model) {
        self.refusal = None;
        // Started by Steam, there is no way to begin without it.
        self.screen = Screen::Prepare { model, with_steam: !self.demo && system::steam_started_us() };
    }

    fn ask_to_open(&mut self, model: Model) {
        if self.opening.is_none() {
            let (to, answer) = mpsc::channel();
            self.finder.open(model, to);
            self.opening = Some(answer);
        }
    }

    fn begin(&mut self, answer: Result<Source, String>) {
        let Screen::Prepare { with_steam, .. } = self.screen else { return };
        let steam = if self.demo { wanted(with_steam) } else { system::steam() };
        match answer.and_then(|source| Recording::start(source, steam, self.demo).map_err(|error| error.to_string())) {
            Ok(recording) => {
                self.refusal = None;
                self.summary = None;
                self.screen = Screen::Record { recording, with_steam, since: Instant::now() };
            }
            Err(error) => self.refusal = Some(error),
        }
    }

    fn finish(&mut self, outcome: Outcome, with_steam: bool) {
        self.finder.go_on();
        self.files.extend(outcome.file);
        self.summary = Some(outcome.summary);
        self.screen = match outcome.next_model {
            Some(model) if !with_steam => Screen::Prepare { model, with_steam: true },
            _ => Screen::Done,
        };
    }

    /// From 0 to 1 and back in a little more than a second.
    fn beat(&self) -> f32 {
        (self.born.elapsed().as_secs_f32() * 5.0).sin() * 0.5 + 0.5
    }

    fn first_screen(&self, status: &Status, cx: &mut Context<Self>) -> Div {
        let card = |number: usize, model: Model, title: &'static str, about: &'static str, cx: &mut Context<Self>| {
            let connected = status.found.contains(&model);
            div()
                .id(number)
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w_0()
                .max_w(px(520.0))
                .p_5()
                .rounded_xl()
                .bg(rgb(CARD))
                .border_2()
                .border_color(rgb(if connected { GOOD } else { CARD }))
                .cursor_pointer()
                .hover(|style| style.border_color(rgb(ASKED)))
                .on_click(cx.listener(move |this, _, _, _| this.choose(model)))
                .child(div().w_full().flex_1().min_h_0().child(drawing::controller(model, None, 0.0)))
                .child(big(format!("{number}. {title}"), 30.0))
                .child(quiet(about, 18.0))
                .child(if connected {
                    div().text_size(px(20.0)).text_color(rgb(GOOD)).child("This one is connected")
                } else {
                    quiet("Not connected now", 20.0)
                })
        };
        column()
            .h_full()
            .gap_4()
            .child(big("Which controller do you have?", 44.0))
            .child(quiet("Click it, or press 1 or 2 on the keyboard.", 22.0))
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .max_h(px(530.0))
                    .flex()
                    .justify_center()
                    .gap_6()
                    .child(card(1, Model::Y2015, "The first one, 2015", "One stick, two round pads", cx))
                    .child(card(2, Model::Y2026, "The new one, 2026", "Two sticks, two square pads", cx)),
            )
            .child(quiet("It only reads the controller, and sends nothing anywhere.", 18.0))
    }

    fn prepare(&self, model: Model, with_steam: bool, status: &Status, cx: &mut Context<Self>) -> Div {
        let found = status.found.contains(&model);
        let steam_is_right = status.steam == wanted(with_steam);
        let steam = match (with_steam, status.steam) {
            (false, Steam::Closed) => ("Steam is closed", ""),
            (false, _) => ("Close Steam completely", CLOSE_STEAM),
            (true, Steam::Running) => ("Steam is running", "If it asks you to sign in, do that first."),
            (true, Steam::Starting) => (
                "Steam is still starting or updating",
                "Wait until its own window opens, and sign in. The very first start downloads a lot.",
            ),
            (true, Steam::Closed) => ("Start Steam", "Wait for its window, and sign in if it asks."),
        };
        let controller = if found {
            ("The controller is connected", "")
        } else {
            (
                "Connect the controller and turn it on",
                if cfg!(target_os = "macos") {
                    "By cable or with its receiver. If the Mac asks to allow the accessory, press Allow. The round button in the middle turns it on."
                } else {
                    "By cable or with its receiver. The round button in the middle turns it on."
                },
            )
        };
        let ready = found && steam_is_right;
        let row = |done: bool, (title, about): (&'static str, &'static str)| {
            div()
                .flex()
                .gap_4()
                .items_start()
                .child(div().mt(px(6.0)).size(px(22.0)).flex_shrink_0().rounded_full().bg(rgb(if done {
                    GOOD
                } else {
                    ASKED
                })))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(big(title, 26.0))
                        .when(!about.is_empty(), |all| all.child(quiet(about, 19.0))),
                )
        };
        let part = if with_steam { "Part 2 of 2: with Steam" } else { "Part 1 of 2: without Steam" };
        column()
            .child(quiet(part, 24.0))
            .child(big("Get ready", 44.0))
            .when_some(self.summary.clone(), |all, summary| {
                all.child(panel().border_2().border_color(rgb(GOOD)).child(lines(&format!("Part 1 is saved. {summary}"), 20.0)))
            })
            .child(
                panel()
                    .gap_5()
                    .child(row(steam_is_right, steam))
                    .child(row(found, controller))
                    .when(!with_steam, |all| {
                        all.child(quiet(
                            "Without Steam the controller moves the mouse and clicks. This program ignores that; just leave its window in front.",
                            18.0,
                        ))
                    })
                    .when(with_steam && !system::steam_started_us(), |all| {
                        all.child(quiet(
                            "Even better: add this program to Steam (Games, Add a Non-Steam Game) and start it there. Only then does Steam's gamepad answer too.",
                            18.0,
                        ))
                    }),
            )
            .when_some(self.refusal.clone(), |all, refusal| {
                all.child(panel().border_2().border_color(rgb(WRONG)).child(lines(&refusal, 20.0)))
            })
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(button("start", if ready { "Start" } else { "Start anyway" }, ready).when(found, |all| {
                        all.on_click(cx.listener(move |this, _, _, _| this.ask_to_open(model)))
                    }))
                    .child(if with_steam {
                        button("enough", "Finish without Steam", false).on_click(cx.listener(|this, _, _, _| {
                            this.summary = None;
                            this.screen = Screen::Done;
                        }))
                    } else {
                        button("back", "Back", false).on_click(cx.listener(|this, _, _, _| this.screen = Screen::Choose))
                    }),
            )
            .child(quiet("There is no hurry: every step waits for you.", 20.0))
    }

    fn record(&self, recording: &Recording, since: Instant, cx: &mut Context<Self>) -> Div {
        let progress = recording.progress();
        let steps = &recording.steps;
        let step = &steps[progress.step];
        let silent = progress.states == 0 && since.elapsed() > QUIET && progress.step > 0;
        let wrong = progress.wrong.map(|bit| {
            let name = steps.iter().find(|step| step.bit == Some(bit)).map(|step| step.name.as_str());
            format!("That was \u{201c}{}\u{201d}. Look for the orange one.", name.unwrap_or("another button"))
        });
        let (color, note) = if progress.passed {
            (GOOD, "Good!".to_owned())
        } else if silent {
            (WRONG, "Nothing comes from the controller. Is it on? If it is, press \u{201c}It sends nothing\u{201d}: that is an answer too.".into())
        } else if let Some(wrong) = wrong {
            (WRONG, wrong)
        } else {
            (DIM, self.count(step, &progress))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .p_5()
            .child(quiet(format!("Step {} of {}", progress.step + 1, steps.len()), 20.0))
            .child(bar(progress.step as f32 / steps.len() as f32))
            .child(big(step.name.clone(), 48.0).text_color(rgb(if progress.passed { GOOD } else { ASKED })))
            .child(div().text_size(px(24.0)).text_center().child(step.place.clone()))
            .child(div().h(px(34.0)).text_size(px(24.0)).text_color(rgb(color)).child(note))
            .child(div().flex_1().w_full().min_h_0().child(drawing::controller(
                recording.model,
                Some(progress.clone()),
                self.beat(),
            )))
            .child(
                div()
                    .flex()
                    .gap_4()
                    // The controller clicks too. Its own click comes together with a press of its button.
                    .child(button("skip", "It does not work, go on", false).on_click(cx.listener(|this, _, _, _| {
                        if let Screen::Record { recording, .. } = &this.screen
                            && !recording.progress().busy
                        {
                            recording.skip();
                        }
                    })))
                    .child(button("stop", if silent { "It sends nothing" } else { "Stop here" }, silent).on_click(
                        cx.listener(|this, _, _, _| {
                            if let Screen::Record { recording, .. } = &this.screen
                                && !recording.progress().busy
                            {
                                recording.stop();
                            }
                        }),
                    )),
            )
    }

    /// How much of the step is done, in words.
    fn count(&self, step: &Step, progress: &crate::record::Progress) -> String {
        if let Some(times) = step.press.filter(|&times| times > 1) {
            format!("{} of {times}", progress.presses)
        } else if let Some(secs) = step.still.or(step.hold) {
            format!("{:.0} s", (secs * (1.0 - progress.part)).ceil())
        } else if !step.round.is_empty() {
            let seen: u32 = progress.round.iter().map(|seen| seen.count_ones()).sum();
            format!("{seen} of {} dots", 8 * step.round.len())
        } else {
            "Press what is lit in orange.".into()
        }
    }

    fn done(&self, cx: &mut Context<Self>) -> Div {
        let first = self.files.first().cloned();
        let list = self.files.iter().map(|file| div().text_size(px(20.0)).child(shown(file)));
        column()
            .child(big(if self.files.is_empty() { "Nothing was recorded" } else { "Done, thank you!" }, 44.0))
            .when_some(self.summary.clone(), |all, summary| all.child(lines(&summary, 20.0)))
            .when(!self.files.is_empty(), |all| {
                all.child(
                    panel()
                        .gap_3()
                        .child(big(if self.files.len() == 1 { "Send this file:" } else { "Send these files:" }, 26.0))
                        .children(list)
                        .child(quiet(
                            "1. Open the folder and the GitHub page with the buttons below, and sign in.",
                            19.0,
                        ))
                        .child(quiet("2. Drag the files into the text field and press Create.", 19.0))
                        .child(quiet("No GitHub account? Send them to whoever gave you this program.", 19.0))
                        .child(quiet("There is only plain text inside, you can look first.", 19.0)),
                )
            })
            .when(self.demo, |all| all.child(quiet("This was a demo: there is nothing to send.", 20.0)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_4()
                    .when_some(first, |all, file| {
                        all.child(
                            button("folder", "Open the folder", true).on_click(move |_, _, _| system::show(&file)),
                        )
                        .child(
                            button("page", "Open the GitHub page", true)
                                .on_click(|_, _, _| system::browse(recording::ISSUES)),
                        )
                    })
                    .child(button("again", "Record again", false).on_click(cx.listener(|this, _, _, _| {
                        this.summary = None;
                        this.screen = Screen::Choose;
                    })))
                    .child(button("quit", "Quit", false).on_click(|_, _, cx| cx.quit())),
            )
    }
}

impl Render for Recorder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.finder.status();
        let screen = match &self.screen {
            Screen::Choose => self.first_screen(&status, cx),
            Screen::Prepare { model, with_steam } => self.prepare(*model, *with_steam, &status, cx),
            Screen::Record { recording, since, .. } => self.record(recording, *since, cx),
            Screen::Done => self.done(cx),
        };
        div()
            .id("all")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACK))
            .text_color(rgb(TEXT))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, _| {
                if matches!(this.screen, Screen::Choose) {
                    match event.keystroke.key.as_str() {
                        "1" => this.choose(Model::Y2015),
                        "2" => this.choose(Model::Y2026),
                        _ => {}
                    }
                }
            }))
            .when(self.demo, |all| {
                all.child(
                    div()
                        .w_full()
                        .py_1()
                        .text_center()
                        .text_size(px(17.0))
                        .bg(rgb(CARD))
                        .text_color(rgb(DIM))
                        .child("This is a demo: there is no controller, it presses by itself"),
                )
            })
            // On a small screen the longer texts can be scrolled.
            .child(div().id("screen").flex_1().min_h_0().overflow_y_scroll().child(screen))
    }
}

/// How Steam should be for this part.
fn wanted(with_steam: bool) -> Steam {
    if with_steam { Steam::Running } else { Steam::Closed }
}

const CLOSE_STEAM: &str = if cfg!(target_os = "macos") {
    "In the menu at the top of the screen choose Steam, Quit Steam."
} else if cfg!(windows) {
    "Right-click its icon near the clock and choose Exit Steam."
} else {
    "In its menu choose Steam, Exit."
};

fn column() -> Div {
    div().w_full().min_h_full().flex().flex_col().items_center().justify_center().gap_6().p_6()
}

fn panel() -> Div {
    div().flex().flex_col().w_full().max_w(px(860.0)).p_6().rounded_xl().bg(rgb(CARD))
}

fn big(text: impl Into<SharedString>, height: f32) -> Div {
    div().text_size(px(height)).font_weight(FontWeight::BOLD).child(text.into())
}

fn quiet(text: impl Into<SharedString>, height: f32) -> Div {
    div().text_size(px(height)).text_color(rgb(DIM)).child(text.into())
}

fn lines(text: &str, height: f32) -> Div {
    div().flex().flex_col().text_size(px(height)).children(text.lines().map(|line| div().child(line.to_owned())))
}

fn bar(part: f32) -> Div {
    div()
        .w(px(760.0))
        .h(px(8.0))
        .rounded_full()
        .bg(rgb(CARD))
        .child(div().h_full().w(relative(part.clamp(0.0, 1.0))).rounded_full().bg(rgb(GOOD)))
}

fn button(id: &'static str, label: &'static str, main: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_6()
        .py_3()
        .rounded_lg()
        .text_size(px(22.0))
        .cursor_pointer()
        .bg(rgb(if main { ASKED } else { CARD }))
        .text_color(rgb(if main { BACK } else { TEXT }))
        .hover(|style| style.opacity(0.85))
        .child(label)
}
