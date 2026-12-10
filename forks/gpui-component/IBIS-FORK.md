# ibisOffice local gpui-component fork

This is an independent fork of the published `gpui-component` 0.6.6 crate. Its source is not part of the ibisOffice source repository.

- Upstream repository declared by the crate: https://github.com/longbridge/gpui-kit
- Upstream source revision recorded in `.cargo_vcs_info.json`: `9765ae2c9a5eccfa13891248a445991e6f6a09d8`, directory `crates/component`.
- Distribution: https://crates.io/api/v1/crates/gpui-component/0.6.6/download
- License: Apache-2.0. Original copyright/license notice is retained in `LICENSE-APACHE`; the full Apache 2.0 text is included in `LICENSE-2.0` (https://www.apache.org/licenses/LICENSE-2.0.txt).
- Local baseline was imported unchanged from Cargo's cached published crate. The upstream repository's raw LICENSE URL at the recorded revision returned 404 at the time of this work; its availability was not assumed.
- ibisOffice fork repository: https://ibis-dev.backlog.jp/git/BCP_STORAGE/gpui-component.git
- ibisOffice consumes this fork as the `forks/gpui-component` Git submodule and a Cargo crates.io patch.

## Modifications by ibis inc. (2026-10-26)

- Place cascading menus to the right of the parent when possible, otherwise to its left.
- If neither side fits, highlight the hovered row without opening its submenu. Click, Enter or the appropriate arrow explicitly opens the submenu and clamps it inside the viewport.
- Use the child menu's width and measured row origin, rather than the parent menu's width, for placement.
- Preserve the existing nested deferred paint order, keyboard navigation, focus and dismiss chain.
- Cap menu width to the viewport; retain existing vertical overflow fitting.
- Add pure geometry tests and an activation-state regression test.

The modified source files carry an ibis modification notice. Original author copyrights remain with their respective owners.

## Modifications by ibis inc. (2026-11-04)

- `popup_guard`: the press that closes a popup (a menu, a dropdown list, a context menu) is not delivered to the element under the pointer. `PopupMenu` reports a press outside that closes it; the window's root and a catcher painted after every popup decide (see the module's comment).

## Modifications by ibis inc. (2026-11-25)

- `PopupMenu::arrow_goes_to_menu_bar`: a top-level menu says whether a left or right arrow is the menu bar's (no submenu or arrow-taking line is selected), so that the editor's bar can move to the next or previous menu (ibisOffice K0070).

## Modifications by ibis inc. (2026-11-25)

- `PopupMenu::painted_bounds`, `PopupMenu::painted_rows`, `PopupMenu::shown_submenu`: read-only accessors for ibisOffice K0074 tests (where a menu is painted, which submenu is shown).

## Modifications by ibis inc. (2026-11-25, K0074)

- `PopupMenu::cancel`: Esc closes one level in every submenu, not only in a menu with access keys.
- `PopupMenu::handle_dismiss`: when a submenu is laid over its parent, a press outside the front menu closes that one level only and is given to nothing; when they do not overlap, the press closes the chain as before.
- `PopupMenu::on_touch_started`, `popup_guard::note_touch_outside`: a finger that goes down on the parent's lines outside an overlapping front submenu closes that submenu at once and the press that follows goes to nothing (the finger's own hover would otherwise close it first and the press would reach the line).
