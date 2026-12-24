//! What the rail shows: one state (`SlackApp::active_nav`), routed here only.
//! A new view is one new file plus its arm in `render_main_view`, replacing
//! its placeholder line in `open_view`.
use crate::app::{NavTab, RightPane, SlackApp};
use fast_slack_core::{Action, PanelKind, SlackChannel};
use gpui::{AnyElement, Context, Window, prelude::*};

pub const SLACKBOT_ID: &str = "USLACKBOT";

/// Unread dot of "Accueil".
pub fn has_unread(channels: &[SlackChannel]) -> bool {
    channels.iter().any(|c| c.unread_count > 0)
}

impl SlackApp {
    /// Sidebar, conversation and right pane of the current view.
    pub fn render_main_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.threads.open {
            let mut parts = vec![
                self.render_sidebar(cx).into_any_element(),
                self.render_threads_stage(window, cx).into_any_element(),
            ];
            // The sidebar lists (drafts, saved, directory) still open beside it.
            if self.right_pane != RightPane::None {
                parts.push(self.render_right_pane(cx).into_any_element());
            }
            return parts;
        }
        // One arm per view: each still shows the conversation shell.
        match self.active_nav {
            NavTab::Home => self.conversation_shell(window, cx),
            // The list of direct messages takes the sidebar's place.
            NavTab::Dms => {
                let list = self.render_dm_list(cx).into_any_element();
                self.with_conversation(list, window, cx)
            }
            NavTab::Activity => self.render_activity(window, cx),
            NavTab::Files => self.render_files_view(cx),
            NavTab::Lists => vec![self.render_lists_view(cx).into_any_element()],
            NavTab::Directory => vec![
                self.render_sidebar(cx).into_any_element(),
                self.render_directory(window, cx),
            ],
        }
    }

    fn conversation_shell(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sidebar = self.render_sidebar(cx).into_any_element();
        self.with_conversation(sidebar, window, cx)
    }

    /// A side column, then the open conversation and its right pane.
    fn with_conversation(
        &self,
        column: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut parts = vec![
            column,
            if self.outbox.open {
                self.render_outbox(cx).into_any_element()
            } else if self.calls.open {
                self.render_calls(cx)
            } else {
                self.render_message_stage(window, cx).into_any_element()
            },
        ];
        // Over the calls, only lists: the rest belongs to a conversation.
        if self.right_pane == RightPane::Panel
            || (!self.calls.open && self.right_pane != RightPane::None)
        {
            parts.push(self.render_right_pane(cx).into_any_element());
        }
        parts
    }

    /// Only one of these takes the conversation's place at a time.
    pub fn close_stages(&mut self) {
        self.outbox.open = false;
        self.calls.open = false;
        self.threads.open = false;
    }

    /// The drafts and huddle stages only exist beside a conversation: leave a
    /// view that has no room for them.
    pub fn leave_full_views(&mut self) {
        if matches!(self.active_nav, NavTab::Activity | NavTab::Files | NavTab::Lists | NavTab::Directory) {
            self.active_nav = NavTab::Home;
        }
    }

    /// A rail entry was clicked.
    pub fn open_view(&mut self, view: NavTab, cx: &mut Context<Self>) {
        // The side list belongs to the view that opened it.
        if matches!(self.active_nav, NavTab::Activity | NavTab::Files | NavTab::Lists)
            && self.right_pane == RightPane::Panel
        {
            self.right_pane = RightPane::None;
        }
        self.threads.open = false;
        self.active_nav = view;
        self.outbox.open = false;
        self.calls.open = false;
        if view != NavTab::Dms {
            self.dm_list_hidden();
        }
        match view {
            NavTab::Home | NavTab::Dms | NavTab::Directory => {}
            NavTab::Activity => self.act(Action::RefreshActivity),
            NavTab::Files => self.open_files_view(cx),
            NavTab::Lists => self.load_saved(),
        }
        cx.notify();
    }

    pub fn open_slackbot(&mut self, cx: &mut Context<Self>) {
        self.open_view(NavTab::Home, cx);
        let existing = self
            .channels
            .iter()
            .find(|c| {
                c.member_ids.len() <= 2 && c.dm_peer_id(&self.current_user_id) == Some(SLACKBOT_ID)
            })
            .map(|c| c.id.clone());
        match existing {
            Some(id) => self.select_channel(id, cx),
            None => self.act(Action::OpenDm {
                user_id: SLACKBOT_ID.into(),
            }),
        }
    }

    /// The workspace's web address, ending with `/`.
    pub fn workspace_url(&self) -> String {
        let domain = &self.active_workspace().domain;
        let host = if domain.contains('.') {
            domain.clone()
        } else {
            format!("{domain}.slack.com")
        };
        format!("https://{host}/")
    }

    /// The workspace in the browser, for what this app does not do itself.
    pub fn open_workspace_page(&self, cx: &mut Context<Self>) {
        cx.open_url(&self.workspace_url());
    }
}
