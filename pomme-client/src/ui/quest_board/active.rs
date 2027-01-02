//! The requests a player has taken on, as their journal lists them anywhere.

use super::paint::{self, Face, RULE, Sign, line, rule, width, words_y};
use super::{GROUP, LIST_Y, Layout, Points, ROW, coins, goal, note, payment, short_pay, strip, t};
use crate::net::waybound::requests::Requests;
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;

/// Draws the window; false when it was left.
pub fn build(frame: &mut Frame, requests: &Requests, offset: &mut usize) -> bool {
    let layout = Layout::new(frame.w, frame.h);
    let (left, top, w, h) = (layout.left, layout.top, layout.w, layout.h);
    paint::panel(frame, [left, top, w, h]);
    let (x, room) = (layout.start(), layout.right() - layout.start());
    let title = t("request.title", &[]);
    line(frame, (x, top + 12.0), room, &title, 1.0, false);
    let slots = format!("{}/{}", requests.active.len(), requests.limit);
    let after = x + width(frame, &title) + 10.0;
    line(frame, (after, top + 12.0), room, &slots, 1.0, false);
    rule(frame, [x, top + LIST_Y - 7.0, room, 1.0], RULE);
    let mut y = top + LIST_Y;
    let heading = match requests.active.is_empty() {
        true => t("request.empty_no_board", &[]),
        false => t("request.your_requests", &[]),
    };
    line(frame, (x, y), room, &heading, 1.0, false);
    y += GROUP;
    let shown = ((layout.foot() - 8.0 - y) / ROW).floor().max(1.0) as usize;
    let most = requests.active.len().saturating_sub(shown);
    if frame.pointer.scroll != 0.0 {
        *offset = match frame.pointer.scroll > 0.0 {
            true => offset.saturating_sub(1),
            false => *offset + 1,
        };
    }
    *offset = (*offset).min(most);
    for request in requests.active.iter().skip(*offset).take(shown) {
        let rect = [x, y, room, ROW - 2.0];
        paint::face(frame, rect, true);
        let (words, below, picture) = note(request);
        paint::item(frame, x + 5.0, y + 4.0, &picture);
        let pay = &request.pay;
        let reward = short_pay(pay, request.experience);
        let steps = strip(frame, pay);
        let own = match steps {
            0.0 => 17.0,
            steps => steps + 6.0,
        };
        let pay_w = own + width(frame, &reward);
        let (from, end) = (x + 25.0, x + room - 6.0);
        let line_y = words_y(y, rect[3]);
        let between = (end - pay_w - from - 5.0).max(1.0);
        let middle = ((between - width(frame, &words)) / 2.0).floor().max(0.0);
        line(frame, (from + middle, line_y), between, &words, 1.0, true);
        let mut at = end - pay_w;
        if steps > 0.0 {
            at = coins(frame, (at, y + 4.0, line_y), pay);
        } else if !reward.is_empty() {
            paint::item(frame, at, y + 4.0, pay.icon());
            at += 17.0;
        }
        line(frame, (at, line_y), end - at + 1.0, &reward, 1.0, true);
        if frame.hovers(rect) {
            let pays = payment(pay, request.experience, request.points, Points::Base);
            frame.tooltip(&[(&goal(request), WHITE), (&below, WHITE), (&pays, WHITE)]);
        }
        y += ROW;
    }
    rule(frame, [x, layout.foot() - 5.0, room, 1.0], RULE);
    let back = [x, layout.foot(), 20.0, 20.0];
    !paint::button(
        frame,
        back,
        &t("ui.back", &[]),
        Face::Sign(Sign::Back),
        true,
    )
}
