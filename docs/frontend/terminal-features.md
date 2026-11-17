# Terminal Features & Keyboard Shortcuts

## Search result navigation

Find, Next and Previous cancel an active smooth-scroll gesture and its queued
scroll target before revealing the selected match. Search jumps use the shared
latest-wins history-anchor path, so wheel scrolling cannot overwrite the jump
or leave search highlights on a different viewport from the terminal text.

## Returning to terminal tabs

When you return to a terminal tab, it repaints the last visible viewport while it
requests a fresh backend frame. Hidden tabs still release their canvas backing
stores. Retained rows cover the viewport, not the full scrollback history.

## Pending Session Chat prompts

Busy Session Chat sends wait in TUIC’s existing idle-gate queue on desktop and mobile. Each host-owned Pending prompt has Cancel and, for Claude, Codex and ego, a compact return-key Send now action. Send now uses one forced-steer flow for all three harnesses: reserve the next ready composer, send Escape to a working turn, confirm idle, then submit the selected full text before ordinary queued inputs or mail wakes. The tooltip reads **Send now: stop the current request**. An idle recipient skips Escape. A prompt already taken by the idle gate is not sent again, and a refused Send now keeps the prompt queued. Native CLI receipts from earlier direct sends remain read-only.

Mobile keeps the visible draft when you switch between Chat and CLI. Chat holds the draft locally; CLI streams it to the native composer. A switch transfers this composer's known native draft without submitting it. Tab and history temporarily use the native composer, then return the result to the local Chat draft before a queued send.

On desktop, returning from Chat to CLI focuses the terminal input. You can type immediately after using the switch, closing Chat Compose, answering in CLI, or falling back from unavailable Chat. Only the active terminal restores focus, and an automatic fallback does not take the caret from an editable field outside that terminal.

Session Chat shows a pulsing **Working…** row after Send and while the terminal reports busy. It disappears when the terminal reports idle or awaits a question or permission answer. Desktop and mobile use the existing session state; Chat does not infer activity from the conversation text.

Consolidated reference for all terminal behaviors, keyboard shortcuts, and configurable features.

The desktop CLI | Chat switch uses shared toolbar density. In both modes it is centred on the Context header and stays above its bottom divider, without adding a separate row. Without Context, both modes reserve one shared control row so content cannot run beneath the switch. Switching modes keeps the switch and content at the same height. At touch widths up to 600px, the Context header and collapsed bar reserve a 48px row for the shared 44px switch; expanded Context keeps the same header clearance.

Terminal Find overlays the grid below the Context and CLI/Chat switch row. Search controls wrap within narrow panes without covering the view switch.

## Answer gutters after resize

When scrollback reflow is disabled, widening a terminal keeps existing text in
its original physical rows. Green answer gutters still cover the retained
soft-wrapped continuation rows. This does not enable reflow or join the text
into wider rows. MCP session creation without dimensions starts at 80 columns
and 24 rows; callers can supply dimensions before starting output.

In an ego reply, whose answers start at column 0, one gutter runs from the
first 💬 sentence to the last one, across the tables, lists, headings and plain
paragraphs between them. A tool row (`✓`/`✗`), an `εgo:` notice, the busy line
or a prompt echo ends it. Indented agents keep the narrower rule: the gutter
joins answers only across blank rows and indented headings.

## Mobile composer focus

The composer border highlights only while its textarea has focus. Tapping the mic releases editor focus without changing the insertion range. Recording uses the red mic icon, not an extra accent border. Keyboard navigation retains the mic focus ring. The blue slash key marks an available action, not retained focus.

## Keyboard Shortcuts

With terminal input focused, Ctrl+Enter sends `ESC [ 13 ; 5 u` when Kitty keyboard flag 1 is active. Identified ego sessions receive the same encoding without negotiation to preserve BusySteer; current ego does not enable its Reedline Kitty guard. Legacy shells and other nonnegotiating agents receive CR. In enhanced mode, Control plus Shift or Alt retains those modifiers in the CSI u parameter. Plain Enter remains CR, Shift+Enter remains ESC CR, legacy Alt+Enter remains CR, and Cmd+Enter stays available to app shortcuts. This applies to desktop and browser/remote grid terminals; Compose has its own editor shortcuts.

### Terminal Management

| Shortcut | Action | Notes |
|----------|--------|-------|
| Cmd+T | New terminal tab | |
| Cmd+W | Close tab/pane | Closes the tab in front of a split if it isn't part of the split (a full-page orphan tab), else the active split pane, or the tab if no split |
| Cmd+Shift+T | Reopen closed tab | Restores last 10 closed tabs |
| Cmd+1–9 | Switch to tab N | First 9 tabs only |
| Ctrl+Tab | Next tab | NSEvent monitor on macOS |
| Ctrl+Shift+Tab | Previous tab | NSEvent monitor on macOS |

### Terminal Content

| Shortcut | Action | Notes |
|----------|--------|-------|
| Cmd+L | Clear terminal | Sends Ctrl+L to shell (clear screen) |
| Cmd+K | Clear scrollback | Clears entire scrollback buffer (common terminal convention) |
| Cmd+C | Copy selection | |
| Cmd+V | Paste | |
| Cmd+F | Find in terminal | Search overlay with match highlighting |
| Cmd+G | Find next match | |
| Shift+Cmd+G | Find previous match | |

### Scrolling

| Shortcut | Action |
|----------|--------|
| Cmd+Home | Scroll to top of scrollback |
| Cmd+End | Scroll to bottom |
| Shift+PageUp | Scroll one page up |
| Shift+PageDown | Scroll one page down |
| Wheel / two-finger | Scroll the scrollback (smooth) |
| Shift+Wheel | Force scrollback scroll, never sent to the app |

**Wheel vs. mouse-reporting apps.** When an app enables mouse tracking, the wheel
is forwarded to it as SGR mouse codes whenever mouse reporting is on, in **either**
buffer — the alternate screen (vim, lazygit, htop) and inline fullscreen TUIs in the
main buffer alike (e.g. `grok --no-alt-screen`, or Claude Code, which enables mouse
tracking without switching to the alt screen). Hold **Shift** to force scrollback
scrolling regardless of mouse mode (consistent with Shift bypassing mouse reporting
for clicks/selection). The scrollbar thumb always moves TUIC history.

Selection repaints use the displayed viewport, including while a local smooth
scroll is ahead of the backend frame. Starting a selection does not restore the
older backend viewport. Search highlights, the block-timestamp toggle and block
folding repaint the same way: they never paint the backend frame over a local
smooth scroll.

**Quantization (forwarded to an app).** A physical wheel notch or trackpad flick
delivers a burst of many small-delta DOM wheel events (macOS reports the whole
momentum decay, not just the initial motion). The forwarded path accumulates those
pixel deltas and emits one SGR notch per full line height crossed, capped at 3 notches
per event in pixel mode (to match native terminal behavior for a single discrete mouse
click); the residual resets on direction reversal and when the gesture goes idle
(200 ms). Line-mode devices (`deltaMode` 1) are rounded to whole lines and clamped to
the viewport row count; page-mode devices (`deltaMode` 2) emit `viewportRows - 1`
notches per event.

**Scrollback scrolling.** The scrollback path (no mouse reporting, or Shift held) is
not quantized: pixel deltas, normalized from line/page mode, drive smooth fractional
scrolling. Gesture acceleration ramps from 0.5x (first screenful of travel) to 1.0x
(after 2 screens) and is capped at 2.0x (after 4 screens); it resets on direction
reversal and when the gesture ends.

### Split Panes

The active host of a split terminal handles its PTY metadata once, even when a hidden flat view is also mounted. A failed resize or listener handshake does not replace a live PTY.

| Shortcut | Action | Notes |
|----------|--------|-------|
| Cmd+\ | Split vertically | Side-by-side, max 4 panes |
| Cmd+Alt+\ | Split horizontally | Stacked |
| Cmd+Shift+Enter | Maximize/restore pane | Toggle zoom on active pane |
| Alt+Arrow Left/Right | Navigate vertical panes | |
| Alt+Arrow Up/Down | Navigate horizontal panes | |

### Panels

| Shortcut | Action |
|----------|--------|
| Cmd+[ | Toggle sidebar |
| Cmd+, | Settings |
| Cmd+E | File browser |
| Cmd+Shift+M | Markdown panel |
| Cmd+Alt+N | Notes/ideas panel |
| Cmd+O | Open file picker |
| Cmd+N | New file (picker for name + location) |
| Cmd+J | Task queue |
| Cmd+B | Quick branch switch |
| Cmd+G | Branches tab |
| Cmd+Shift+D | Git operations panel |
| Cmd+Shift+E | Error log |
| Cmd+Shift+A | Activity dashboard |
| Cmd+Shift+W | Worktree manager |
| Cmd+Shift+M | MCP servers popup |
| Cmd+Shift+G | Diff scroll view |
| Cmd+? | Help panel |

### Navigation

| Shortcut | Action |
|----------|--------|
| Cmd+P | Command palette |
| Cmd+Shift+K | Prompt library |
| Cmd+Shift+R | Run saved command |
| Cmd+R | Reload active web/preview tab |
| Cmd+Shift+F | Search file contents |
| Cmd+Ctrl+1–9 | Quick branch switch (hold Cmd+Ctrl, press number); in the Global Workspace it switches to tab N |

### Zoom

Desktop terminal Chat and AI Chat use the shared scale in `styles/chat-tokens.css`: 14px plus the terminal font-size delta from the configured default, bounded to 8–32px. Terminal Chat reads its own terminal; AI Chat reads the active terminal and uses zero delta when none is active. Reset restores the 14px reading size. Mobile retains its device-local reading preference.

| Shortcut | Action |
|----------|--------|
| Cmd+= / Cmd++ | Zoom in |
| Cmd+- | Zoom out |
| Cmd+0 | Reset zoom |

## Terminal Behaviors

### Copy on Select
Auto-copies selected text to clipboard when text is selected in terminal. Configurable in settings (`copy_on_select`, default: on).

### Link Activation
How a detected link (URL, file path, `file://`, or OSC 8 hyperlink) opens is configurable via the **Open links on** Terminal setting (`terminal_link_activation`, default: `click`):
- **Click** — a plain click opens the link.
- **⌘Click / Ctrl+Click** — the underline is hidden until Cmd (macOS) or Ctrl (Windows/Linux) is held; holding it reveals the underline and pointer cursor, and modifier+click opens the link.
- **Never** — click never opens a link; right-click's Open/Copy-link menu is the only way to activate one.

### OSC 1337 Commands
Backend-parsed (see `docs/backend/alacritty-integration.md`'s OSC 1337 section for the full per-command table); the frontend's role is limited to three of them:
- **`StealFocus`/`RequestAttention`** — no frontend involvement (`pty.rs` calls the Tauri window APIs directly), gated by `osc1337_focus_attention` (default: on).
- **`OpenURL`** — the backend raises a confirm request over the same wire `ui action=confirm` MCP requests use; `McpConfirmHost.tsx` renders it with no OSC-1337-specific frontend code. Only once confirmed does the backend emit `pty-open-url`, picked up globally by `PtyOpenUrlHost`/`stores/ptyOpenUrl.ts` → `handleOpenUrl` (the same allowlisted opener as URL Click, below).
- **`Copy`/`CopyToClipboard`+`EndCopy`** — reuse the existing OSC 52 `pty-clipboard-store` event (unsuffixed, dual-emitted on both the desktop window and `/events` SSE — filter by `session_id` in the payload, not by a per-session suffix) and `handleOsc52ClipboardStore` path; no separate frontend handling. Excluded from `relay_client.rs`'s `is_relayable` — clipboard text never leaves the host via a relay.

### Smart Selection
Double-click word selection is configurable and rule-driven, mirroring iTerm2's Smart Selection. Configurable via the **Smart Selection** settings tab (see [Settings — Smart Selection](../user-guide/settings.md#smart-selection)).

**Word boundaries** — what a double-click expands to when no smart rule matches (`word_selection_mode`, default `characters`):
- **Character list** (`word_separators`) — a literal set of characters that break a word. Whitespace/control characters are always separators regardless of this list.
- **Regular expression** (`word_selection_regex`) — `|`-joined alternates; the longest match at each position joins onto the adjacent alnum/underscore run (e.g. adding `https://` lets a double-click on a URL's host include the scheme).

**Smart selection rules** (`smart_selection_rules`, default: the built-in set) — each rule has a regex and a precision class (`very_low`…`very_high`, weighted `0.00001`…`1000000`). At the click position, every enabled rule's matches spanning it are scored `precision × matchLength`; the highest score wins (`findSmartMatches` in `smartSelection.ts`, ported from iTerm2's `iTermTextExtractor.m`). `double_click_action` (`word`/`smart`, default `smart`) decides whether a plain double-click tries the rule engine first; quad-click (4 rapid clicks) always does, regardless of that setting. The scanned text window spans `SMART_SELECTION_RADIUS` (2) rows above/below the click, joined across soft-wrapped rows.

An empty `smart_selection_rules` means "use the built-in default set" (`DEFAULT_SMART_SELECTION_RULES` in `smartSelectionDefaults.ts`): iTerm2's ten built-in rules (word, C++ `namespace::identifier`, path, quoted string, Java/Python include path, `mailto:` URL, Objective-C selector, email address, HTTP URL, SSH URL, Telnet URL) plus dev-terminal extras (git commit SHA, `file:line:col`, semver, IPv4, IPv6, UUID, issue key like `ABC-123`, and `#NNN` issue reference — the last disabled by default as too generic).

**Rule actions** — a rule may offer actions (Copy, Open URL, Open File, Send Text, Run Command, Ask AI), each with a parameter template supporting `\0`-`\9` (match/capture groups), `\d`/`\u`/`\h` (cwd/user/host) substitution (`substituteActionParameter`). Actions surface in the right-click context menu when the click lands on a match. The menu lists **every** rule that matches (`findSmartMatches`, one entry per rule, best score first) — precision only decides which rule a gesture selects or runs and the order of the groups, never which rules appear. Each rule is its own group: a non-interactive header (`ContextMenuItem.header`) naming the rule, then its actions, with a divider between groups; the header is omitted for a rule left with a blank name. A detected link (URL or existing file path) does not hide any rule: its Open/Copy-link pair is shown as a separate **Link** group after the rule groups, so a path can offer both a rule's actions (e.g. a custom "Open in Imark" for `.md` files) and the link's own Open. To keep the menu useful, **built-in Copy-only rules** (an untouched shipped rule whose every action is Copy — the `\S+` word, Java/Python include path, IPv4, …) are hidden whenever anything more specific is on offer: another matching rule, or a detected link. If nothing more specific exists, only the best-scoring built-in Copy group is kept. A built-in you have edited counts as your own rule and is never hidden (`selectMenuMatches`, `smartSelectionMenu.ts`). At most one action per rule may be marked default — Option/Alt+double-click runs it directly, in addition to selecting the match. **Typing into the terminal vs running a command — two action kinds.**

- *Send Text* (`send_text`) types the text into the terminal you clicked, as if you had typed it. Its **Press Enter** option (`send_return`) is `never` (the default; nothing is stored) or `when_safe`, which presses Enter only if `shouldAutoSubmitSuggestion` allows (same metacharacter-safety heuristic as OSC 7770 suggestion chips: always with an agent in the foreground, in a plain shell only when `isInertShellText` holds — the text is made only of letters, digits, spaces and `_ . / : @ % + = , ~ -`). It is an ALLOWlist on purpose: the earlier denylist (`; & | \` $ < >` and newlines) approved text a shell still executes — zsh runs code from the glob qualifier `/(e:'cmd':)`, fish from the substitution `x(cmd)`, and neither contains a denied character (both reproduced). The gate is shared with the OSC 7770 suggestion chips, which therefore get the same protection. There is deliberately no "always": forcing Enter on untrusted terminal text is the injection that check exists to prevent — Run Command quotes its values and is the safe way to run something unconditionally.
- *The older `run_command` kind* (once labelled "Send Command") is Send Text with Press Enter: when safe, and was folded into it so there is one kind to understand. Saved rules and exports still carry it, so it stays valid, and `canonicalAction` (`smartSelectionTypes.ts`) is the one place that says what it means: the dispatcher, the Settings editor, the built-in-update hash and the export comparison all read an action through it. It is **not** rewritten on load — a saved rule is only re-saved in the new spelling when the user edits it in Settings (the editor shows it as Send Text with Press Enter: When safe) — so a rule nobody touched keeps working in a build that does not know the option, if one shares the config directory.
- *Run Command* (`run_background`) does not type into the terminal you clicked. Its **Run** option (`run_in`) is `background` (the default) or `new_terminal`. The id predates the second mode; the older, separate `run_command_new_terminal` kind still works exactly as before (unquoted) and is shown as "Run Command in New Terminal (older form)" only on an action that already has it, never offered for a new one.

An option is stored only when it differs from its default, and changing an action's kind drops the old kind's option. Details of Run Command:

- **How untrusted text stays out of the shell's grammar (both modes).** The matched text is untrusted terminal output (a file name in `ls` output can contain `$(...)`), so it is never placed *in* the command line. `buildRunCommandScript` (`smartSelection.ts`) rewrites each placeholder (`\0`-`\9`, `\d`, `\u`, `\h`) into a variable reference — `TUIC_M0`…`TUIC_M9`, `TUIC_D`, `TUIC_U`, `TUIC_H` — and returns the values separately; a shell expands a variable's value as data and never parses it again, so nothing the template author wrote around the placeholder can turn a value into syntax. The form of the reference follows the quoting around it, so the command keeps meaning what they intended: a bare `\0` becomes `"${TUIC_M0}"`, `"<\0>"` becomes `"<${TUIC_M0}>"`, and `'<\0>'` becomes `'<'"${TUIC_M0}"'>'` (a single-quoted string cannot expand a variable, so the quote is closed around it). An unmatched group is an empty value. The command line is **POSIX `sh` syntax whatever your shell is**, and is run by `/bin/sh`. The template's own text is otherwise left exactly as written (`\n`, `\\` keep their meaning). Quote tracking covers `'…'`, `"…"`, backslash escapes and `#` comments (an apostrophe in `# don't` is not a quote); it does not model heredocs (a placeholder in a heredoc body gets the unquoted form, so the body shows a pair of double quotes around the value) or nested `$( )` quoting, and where it is wrong the command misbehaves (a stray quote, a split word) — it still never executes a value, because no value is in the text the shell parses. Two things the author can still do to themselves, since the shell is then told to read a value as code on purpose: put a placeholder inside `$(( ))`, `[[ … -eq … ]]`, `let` or `declare -i` (bash and ksh evaluate a variable's contents as arithmetic there, including `x[$(cmd)]`) or pass it to `eval` / `sh -c`. A placeholder inside a nested `"$(cmd \0)"` gets the unquoted form, so a value with spaces becomes several arguments to that `cmd`. Tested by running the generated scripts through a real `/bin/sh` with hostile values in every quoting context, with a control showing the same text pasted into a command line does run. A value that starts with `-` is still one word, but the tool may read it as an option; put `--` before the placeholder if that matters.
- **In a new terminal.** Opens a tab in the terminal's folder and types ONE line into it: the values as one-shot assignments, then the script handed to `/bin/sh` — `TUIC_M0='…' /bin/sh -c '…'` (`typedRunLine`). Both the values and the script are POSIX single-quoted, which is only sound where the shell parses single quotes the POSIX way, so the backend is asked first (`run_command_shell_support`, `POST /exec/shell-support`): **bash, zsh, ksh, dash and sh are supported; fish, tcsh/csh, nu, elvish, xonsh and pwsh are not**, and for those nothing is opened or typed and a toast says which shell and suggests "In the background". Fish is the one that was measured to break (`\'` inside single quotes is an escape there, so a value like `\' ; cmd #` escapes the quoting); the others are unverified. A missing or malformed answer counts as unsupported. Two more refusals, each with a toast and nothing opened: a value that contains a control byte (the working directory, `\d`, comes from OSC 7 and is percent-decoded raw; the shell's line editor acts on `^C`/`^U` whatever quotes surround them, so a crafted folder name could end the line early and run the rest as a command), and a typed line over 1000 bytes (a shell that has not reached its line editor yet drops everything past `MAX_CANON`, newline included, leaving half a command at the prompt). The check runs against the shell in Settings → Shell, and a `.zshrc` that `exec`s a different shell afterwards is outside what it can see. The terminal's output is visible, which makes this the way to debug a rule that fails in the background. The older `run_command_new_terminal` kind is unchanged and does none of this.
- **In the background** (`run_background_command`, `background_command.rs`):
  - *How it runs.* Always `/bin/sh -c <script>` with the values in the environment, in the shell chosen in Settings → Shell (the default `$SHELL` when none is chosen), the same one a new terminal gets. If the shell is zsh, bash, fish or ksh it is started first as a login *and* interactive shell (`-l -i -c`) running a constant wrapper, `exec /bin/sh -c "$TUIC_RUN_COMMAND"`, so it reads the same profile and rc files a terminal tab does — a GUI app inherits launchd's minimal `PATH`, which would otherwise lack `/opt/homebrew/bin` or whatever `.zshrc` adds — and the script reaches `sh` through that environment variable, never through the wrapper's text. For any other shell (tcsh/csh, nu, elvish, xonsh, pwsh, dash) it runs `/bin/sh -c` directly with the app's environment, so your login `PATH` is not applied. `/bin/sh` is absolute so a `sh` earlier on your `PATH` cannot stand in. The environment is the app's own, **not** the stripped allowlist `smart_prompt::execute_shell_script` uses: that policy exists so a repo-controlled Smart Prompt cannot read API keys, whereas a rule is the user's own and exists to launch their own tools. The process is in its own process group.
  - *The `env` a caller sends is restricted.* Only `TUIC_M0`…`TUIC_M9`, `TUIC_D`, `TUIC_U` and `TUIC_H` are accepted (nothing else: not `PATH`, `LD_PRELOAD`, `BASH_ENV`), each value at most 8 KiB and 32 KiB in total, no NUL; anything else is refused before a process starts. Over HTTP that includes remote clients.
  - *Working directory* is the terminal's, so a relative path in the match (`docs/a.md`) resolves as it would there; with none known, the user's home.
  - *Nothing is connected to TUIC.* stdin, stdout and stderr are all `/dev/null` — not a pipe, not a file. A pipe's read end closes when TUIC quits and the command's next write then kills it with `SIGPIPE` (measured: a command that logs after TUIC exits dies; the same command with a file survives), and a file would grow without bound for a chatty command. With nothing connected, quitting TUIC changes nothing for a running command: the OS hands it to `launchd` and it carries on, so there is no quit warning. The price is that a failure reports only how the command ended, not what it printed.
  - *Outcome.* The command is never killed and has no deadline (`imark` stays open as long as the review does). The call waits 5 s (`GRACE`) and returns `succeeded`, `running` (still going; left running and reaped while TUIC lives) or `failed {exit_code}`. Success and `running` are silent; a failure within that window raises a "Command failed" toast: 127 reads "not found — has to be on the PATH the command runs with", 126 "could not be run", a signal "was stopped by a signal", any other code "exited with code N" with a pointer to "In a new terminal" for the output. A command that could not be started at all raises "Couldn't run command". Because the result is only awaited for the 5 s grace window, a command that fails LATER (or whose slow login-shell startup used up the window) is never reported — the reason to use "In a new terminal" for anything long-running that you need to watch. It is not supported on Windows yet (`DEFERRED` in `background_command.rs`: the command line is POSIX `sh` syntax run by `/bin/sh`, which Windows does not have).
  - *Transport.* `run_background_command` has an HTTP twin, `POST /exec/background-command`, gated by `require_local_or_auth` like `/exec/shell-script`; a remote client runs the command on the backend host, where the terminal lives.
- **Import.** A rule with a Run Command (either mode) action imports disabled like the other command-running kinds. `ask_ai` drafts the text into the AI Chat composer and opens the panel (`askAiAboutText`); while AI Chat is disabled it does nothing but show a warning toast, so the hidden panel's visibility flag is never set.

**Left-click on a link** runs the default action of the best matching rule *you wrote or edited* instead of the built-in open; with no such rule it falls back to the normal link open (`pickLinkClickRule`). Untouched built-in rules are skipped on purpose: their defaults (Open URL / Open File) are what link-open already does, and link-open additionally verifies a path exists and honours `:line:col`, OSC 8 targets and soft-wrapped paths. It only applies where a link is underlined and activated per **Open links on**. With an agent detected in the terminal, or any program other than the shell in the foreground (vim, a REPL, ssh, a pager, an agent that has only just started — asked of the backend with `has_foreground_process`, and an unanswerable question counts as busy), a rule whose default action TYPES into the terminal (Send Text, or the older `run_command`) is skipped — a single click would send the match to that program as input — and the click falls through to the next rule or the normal link open; rules that do not type (Run Command, Copy, Open File) still run. It is also not applied with Alt held: Option/Alt+double-click is its own gesture (above), and a real double-click delivers a click before its second press, so running the rule on that click too would run it twice.

**Built-in rule updates** (`smartSelectionReconcile.ts`, applied once at startup by `applyBuiltInRuleUpdates` in the main window). Saving any rule writes the whole shipped set into `config.json`, so a rule a release changes would otherwise never reach anyone who customized something. Each saved copy of a built-in carries `built_in_hash`, the hash of the shipped definition it was last reconciled against, so "did the user edit this?" is a comparison of two hashes (`ruleContentHash`, which ignores the on/off switch) and needs no history of old releases. When the shipped rule has changed: an **unedited** copy is replaced in place with the new version (keeping its on/off switch); an **edited** copy is left exactly as written and the new version is added right after it as a **disabled** rule named `<name> (updated)`. Either outcome raises one toast with a **Go to the rules** button that opens Settings → Smart Selection. A copy saved before `built_in_hash` existed is only stamped with the current shipped hash, silently: whether it was edited is unknowable, so it is treated as edited if it differs from the shipped rule and as untouched if it matches. `built_in_hash` is never exported or imported. A shipped rule the user deleted stays deleted, and a newly shipped rule is not added to an already-customized list (there is no record of which shipped rules the user has seen).

**Export/Import** (`smartSelectionExport.ts`) — the Smart Selection tab's toolbar exports the
effective rule set (`all`/`modified`/`custom`, same scope semantics as Smart Prompts) to a
`tuicommander-smart-selection-rules`-kinded JSON file via the native Save dialog, and imports one
through a NEW/CONFLICT review dialog (`RuleImportDialog`, built on the shared
`ImportReviewDialog` — see `docs/user-guide/smart-prompts.md`'s Import & Export section for the
UI this mirrors). Built-in/custom/modified is derived from `DEFAULT_SMART_SELECTION_RULES` id
membership rather than a stored flag; `differsFromDefaultRule`'s `actions` comparison is
positional (order is the menu order and decides which action is default), not set-like. A rule
carrying a `run_command`, `run_command_new_terminal`, `run_background`, or `send_text` action always imports with
`enabled: false`, mirroring how a `shell`/`api` Smart Prompt imports disabled. Because the
stored `smart_selection_rules` is `[]` until the user customizes something (meaning "use the
defaults"), merging an import always writes back the full effective list — importing even one
custom rule permanently materializes every built-in rule into `config.json`, same as editing a
single rule already does; "Restore built-in defaults" remains the escape hatch.

### URL Click
Cmd+Click on URLs in terminal output opens them in the system browser (via the allowlisted `openUrl` helper — `http`/`https`/`mailto` only). URL detection handled by the native terminal link parser. Dotted link underlines and solid hover underlines, including soft-wrapped file URLs, follow the text during smooth scrolling. Verified underlines remain visible when unrelated cells or full grid frames redraw; changed link text removes the old underline before asynchronous verification completes.

### File Path Click
Clickable file paths in terminal output resolve against the terminal working directory when relative. Sentence periods are excluded from heuristic path targets, including paths in soft-wrapped lines. Existing files open in their viewer or editor; directories open in the File Browser. `file://` URLs are accepted too, and every path is verified against the filesystem before it is underlined.

### Tab Features
- **Middle-click** closes tab
- **Right-click** context menu: Close, Close Other, Close Right, Rename, Detach to Window, Move to Worktree, Pin/Unpin, Copy Path
- **Drag-and-drop** to reorder tabs
- **Double-click** tab title to rename
- **Unseen activity badge** when tab has new output
- **Window reload recovery** keeps non-terminal tabs (files, diffs and generated/iframe panels), their order, pin state and selected pane in the same window. Editor drafts retain their disk baseline so an external change still shows a conflict. Draft writes are coalesced for 400 ms and bounded to 1,000,000 characters including baselines; oversized drafts are omitted with a warning, so save large files first. This does not add cross-window or app-restart persistence.

### Split Panes
- Max 4 panes per branch
- Drag divider to resize
- Flexible ratios preserved across layout changes
- Modes: "separate" (independent tab bars) or "unified" (shared tab bar)

## Inline Images (color-tools plan, Phase 5)

iTerm2's OSC 1337 inline-image protocol and the Kitty graphics protocol are
both parsed and rendered end to end — see `docs/backend/pty.md`'s "iTerm2
Inline Images" and "Kitty Graphics Protocol" sections for the wire-protocol
scope. This section covers the frontend half: how a reserved placement
actually gets pixels on screen.

- **A dedicated canvas layer** (`imageCanvasRef`/`ictx` in `CanvasTerminal.tsx`)
  sits between the glyph/background canvas and the cursor/selection overlay —
  an image occludes text underneath it, but never the cursor or a selection
  highlight drawn on top. Sized and dpr-scaled identically to the overlay
  canvas, repainted from `repaintOverlay` (so every existing overlay-repaint
  trigger — resize, scroll, frame update, hover — refreshes images too, with
  no new call sites to remember).
- **`imageLayer.ts`** (`ImageLayer` class) owns two pieces of per-terminal
  state: the current placement set (`Map<placementId, ImagePlacement>`) and a
  decoded-bitmap cache keyed by image id, so multiple placements of the same
  image share one decode.
  - **Coordinate math**: a placement's `absRow` (eviction-stable — see
    `alacritty_terminal::event::ImagePlacementInfo`'s doc comment) converts to
    an on-screen row via `absRow - frame.historyBase - frame.historySize +
    frame.displayOffset` — the exact formula `DecodedFrame.historyBase`'s own
    doc comment already documents for the scroll row cache. A placement whose
    row range is entirely outside `[0, frame.screenRows)` is skipped without
    even starting a bitmap fetch.
  - **Decode**: bytes come from the existing `terminal_image_bytes` command,
    wrapped in a `Blob` and handed to `createImageBitmap` — which only decodes
    a real image container (PNG/GIF/JPEG). Kitty's raw `f=24`/`f=32` formats
    (no container; mpv/blackcat) have no container for `createImageBitmap` to
    sniff, so `imageLayer.ts`'s `decode()` first calls the `terminal_image_meta`
    command (mime + intrinsic width/height); when the mime is `"raw-rgb"` or
    `"raw-rgba"` it manually expands the bytes into an RGBA `Uint8ClampedArray`
    (RGB gets alpha=255 synthesized) and builds an `ImageData` for
    `createImageBitmap` instead of going through `Blob`. A size mismatch
    between the declared dimensions and the byte count is treated as a decode
    error (`decodeRawPixels` returns `null`) rather than corrupting the canvas.
- **Transport — a new event pair, not a new binary-frame bit.** The existing
  grid-frame binary header has zero free bits (`canvasTerminalUtils.ts`'s
  per-cell attrs byte and header flag bytes are fully packed), so placements
  ride the same JSON-event mechanism as `cwd`/`osc133`: `image-placement`
  (one new/updated placement) and `image-placements-cleared` (alt-screen
  switch, Kitty `a=d,d=A`/`a=d,d=I` — see `mcp_http/session.rs`'s
  `grid_ws_frame` for the WS JSON shape and the desktop `pty-image-placement-*`
  Tauri event for the IPC twin; both carry identical field names).
- **Reconnect/new-client hydration**: the live event stream only carries
  placements created *after* a listener attaches, so `ImageLayer.hydrate()`
  calls the `terminal_image_placements` command (Tauri + HTTP, identical
  `[placementId, imageId, absRow, col, rows, cols, zIndex]` tuple-array
  shape) once after the initial grid subscribe and again on every
  `resubscribe()` — verified against a live `make dev` instance: a full page
  reload still shows a previously-displayed image with no live event
  involved.
- **Unicode virtual placeholders** (`U=1`; color-tools plan, Phase 7 —
  image.nvim, snacks.nvim, yazi's modern driver) need no frontend changes at
  all: `image_placements()` groups cells by `placement_id` regardless of
  which backend path attached them (terminal-reserved-footprint or a
  placeholder character's own resolved id), so this renderer already covers
  them once the backend attaches the `CellExtra.image` ref.
- **Z-index: full compositing, split-mode-on-demand.** A session paints
  through the single fused `canvasRef` (`gridRenderer.paintGrid`) exactly as
  before, until the first `z<0` placement arrives — `ImageLayer.hasNegativeZ()`
  becomes true and `CanvasTerminal.tsx`'s `switchToSplitCompositingIfNeeded`
  flips a one-way `usesSplitCompositing` flag, lazily builds a second
  `GridRenderer` bound to the new `glyphCanvasRef`, and from then on paints the
  5-layer stack every frame: `canvasRef` (background-only, opaque default fill
  + explicit per-cell bg via `gridRenderer.paintGridBackground`) →
  `belowTextImageCanvasRef` (`ImageLayer.paintBelowText`, `z<0`) →
  `glyphCanvasRef` (transparent, text+decorations only, via
  `glyphRenderer.paintGridGlyphs`) → `imageCanvasRef`
  (`ImageLayer.paintAboveText`, `z>=0`) → `overlayCanvasRef` (cursor/
  selection/search, unchanged). The switch never reverts for the life of the
  session. Kitty's extreme `z < INT32_MIN/2` sub-band (below a *non-default*
  background) is folded into the same "below text" band as ordinary `z<0`
  rather than getting a sixth canvas — no target tool in the coverage table
  relies on that sub-band being visually distinct from ordinary `z<0`.
  `gridRenderer.ts`'s `paintGridBackground`/`paintGridGlyphs` are an exact
  decomposition of `paintGrid` (see `gridRenderer.test.ts`'s split-compositing
  regression guard), so the fused fast path's output is provably unchanged.
- **Raw pixel formats**: see the Decode bullet above — now handled.
- **Overwrite detection**: a placement's cells being overwritten by ordinary
  text (rather than an explicit Kitty `a=d` or an alt-screen switch, both of
  which do notify the renderer) has no spare wire bit to signal "this cell's
  image ref was just dropped." `ImageLayer.verifyOverlapping()` closes most of
  this gap heuristically: whenever an ordinary dirty-row update touches a row
  a live placement occupies, it re-checks that placement's *top-left cell
  only* via the existing single-cell `terminal_image_ref_at` lookup, and drops
  the placement if the ref no longer matches. This is deliberately narrower
  than perfect — a partial overwrite within a placement's rectangle that
  leaves the top-left cell untouched is not caught — but covers the common
  case (a shell prompt or new text overwriting the placement's origin) without
  a per-cell wire-format change. Fails open (keeps the placement) if the
  verify call itself errors.
- **Retrying a fetch that raced deferred backend decode** (2026-09-11): Kitty
  image decode now runs off the backend's `vt_log` lock (see
  `docs/backend/pty.md`'s Kitty Graphics Protocol section), which means a
  placement's geometry can be known — and a placement event fired — slightly
  before its bytes are actually fetchable via `terminal_image_bytes`.
  `ImageLayer`'s `bitmaps` cache never retries a `"loading"`/`"error"` entry
  on its own (a single failed/empty fetch is permanent — locked in by an
  existing test), so a first paint attempt that raced the still-in-flight
  decode would otherwise mark a real image permanently failed. Fixed with
  `ImageLayer.invalidateImage(imageId)`, wired to a new `image-decoded` event
  (`CanvasTerminal.tsx`, same `transport.onEvent` pattern as
  `image-placement`) the backend fires once decode actually completes — this
  clears the cache entry so the next paint attempt tries again. Never fired
  for a decode that ultimately fails; the existing "no bytes, don't retry"
  default already matches that outcome.

## Configurable Settings

| Setting | Default | Description |
|---------|---------|-------------|
| `copy_on_select` | `true` | Auto-copy terminal selection to clipboard |
| `confirm_before_quit` | `true` | Show dialog when quitting with active terminals |
| `confirm_before_closing_tab` | `true` | Show dialog when closing tab with running process |
| `split_tab_mode` | `"separate"` | Tab bar mode for split panes |
| `tab_ordering_mode` | `"grouped-by-type"` | Tab ordering: "grouped-by-type", "terminals-first", "free" |
| `intent_tab_title` | `true` | Show agent intent as tab title |
| `suggest_followups` | `true` | Show suggested follow-up actions from agents |
| `bell_style` | `"visual"` | Terminal bell: "none", "visual", "sound", "both" |
| `prevent_sleep_when_busy` | `false` | Prevent system sleep while terminal is busy |

### Mobile queued prompt disclosure

The mobile CLI queued panel shows only entries whose server origin is `user_command`; server notices and spawned initial prompts stay in the FIFO but do not appear or count here. Clear all removes only the listed user prompt IDs. Hide/Show folds the item list into one count control. It retains the existing server FIFO snapshot and count, with no second queue. Successful snapshots with no user prompts reset the local disclosure; newly queued work opens again. Cancel and Clear all remain available after reopening, and read/action errors remain visible while hidden. In a connected session without a native question, **Steer** stops the current request and sends only the selected prompt, if the host supports steering that entry and has not held it. A refused attempt shows an error and refreshes the list from the host.

### Collapsed Compose queue count

The collapsed handle has transparent chrome and muted text at rest. Hover or keyboard focus reveals its background and border. The label and queue count stay fully opaque.

The CLI Compose button shows a muted count pill for all pending FIFO entries,
including user commands and TUIC messages. It hides at zero and follows the
backend session state without opening the editor. Hover or keyboard focus loads
the command/message breakdown; the count remains available if details fail.

### Compose editor size

Terminal Compose uses the shared auto-grow control bounds: one control line when empty (36px desktop, 44px touch), intrinsic CodeMirror growth for newlines and wrapping, and the existing 96px editor maximum. Longer drafts scroll inside the editor. Clearing or successfully submitting a draft restores the minimum. The queue list keeps its independent height cap. Desktop CLI Compose reserves only the shared minimum editor row plus its natural footer height. Additional editor, image, or queue content overlays upward without changing terminal geometry. Outside Compose focus, the desktop editor collapses to its shared minimum and scrolls the retained draft; refocusing restores intrinsic overlay growth. Neither focus transition changes the grid. Closing releases the reservation. Chat remains fully docked; mobile retains its existing overlay and pin behavior.

### Compose editor shortcuts

The newline legend shows only Ctrl+Enter. A panel-relative CSS container query hides shortcut hints at widths up to 640px, including split terminals inside a wide window. The footer does not wrap its hints around the action controls.

In the terminal Compose panel, Enter sends the draft. Ctrl+Enter and Shift+Enter insert a new line. Shift+Ctrl+Enter queues for the next idle moment when an agent is detected. Enter used to confirm an IME candidate does not submit the draft. These shortcuts do not change native terminal keybar controls.

## Mobile stream recovery

Mobile CLI output releases a terminal subscription when the transport reports exit, including retry exhaustion. Visibility resume starts a fresh subscription if none remains and the session poll has not confirmed the session ended. Retired stream callbacks cannot close a newer subscription or change its connection error state. Handshake retries retain their three-second initial delay and 30-second backoff cap; hidden pages do not start a scheduled retry.

### Unsized pane diagnostics

Canvas sizing retries run only for a visible pane connected to the layout. A pane
that stays unsized for 120 animation frames logs a warning. Hiding or closing the
pane cancels the retry; showing it starts a new measurement.

Restored PTY sessions attach their event listeners before the first layout pass.
The reconnect resize waits for that attachment and reuses successful listeners
instead of adding another API-error consumer. If the initial handshake failed,
reconnect retries the attachment once. Suspend detaches them; resume attaches the replacement PTY once.

Claude native question cards in desktop PTY Chat and mobile keep wrapped answer
labels separate from the selected option's monospace preview. They retain the
question tabs and the native Chat about this action. Hidden options still use
explicit previous/next/select controls rather than guessed labels.

### Expanded Chat tool rows

Expanded tool rows use theme colours for Bash/execute commands, flags, strings and operators. Read, Edit and Write keep the tool name separate from the path; other tools retain readable text. The collapsed activity summary and row sizing are unchanged.

### Pending Chat prompts

In an open terminal Chat view, a submitted composer prompt appears immediately as a muted **Pending** bubble. Several prompts stay in send order while the agent works. A matching new user message from the native transcript replaces its bubble and removes older unmatched bubbles, since the CLI handles sends in order. A local slash command or rewritten prompt therefore cannot block later receipts. Adapter-redacted or truncated text can remain pending until a later matching prompt arrives or Chat closes. Failed sends remove their own feedback; ordinary activity and idle signals do not. This applies to the shared Claude, Codex, Grok and ego transcript presentation, but does not add queueing support to a CLI that lacks it. TUIC cannot preview prompts typed in the hidden CLI or sent outside this client. The CLI owns its queue; pending bubbles have no Cancel action and are not persisted when Chat closes.

### Recall a host-owned pending prompt

With an empty desktop Compose editor, press **ArrowUp** to withdraw the newest
user command from TUIC's idle-gate queue and edit it. Notices and initial prompts
are not recalled. The command is restored only if queue removal succeeds before
delivery. A normal Send's muted **Pending** bubble belongs to the native CLI and
cannot be withdrawn by this action. AI Chat's shared ACP composer supports the
same shortcut for text-only queued turns. Nonempty drafts and slash menus keep
their normal arrow-key behavior.

### Compose queue item actions

The Compose **N queued** list has a labelled **Cancel** action for each item and keeps **Clear all**. Supported items also show **Steer**, which uses the same backend delivery as Session Chat Send now. Claude Code, Codex and ego interrupt the running turn, confirm idle, then submit the selected full text. The tooltip states that the current request stops. Steer is hidden while a native question waits.

Externally created PTY tabs show their cyan underline only while that terminal tab is focused; inactive tabs retain their status dot without an underline.
