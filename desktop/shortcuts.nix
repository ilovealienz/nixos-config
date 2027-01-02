# nxshortcuts (Super+/, nx keys): searchable shortcuts list. Update it when bindings
# change.
# Source: ../pkgs/nxshortcuts/main.go
{ config, pkgs, lib, osConfig, ... }:
let
  # [ keys ] "what it does" "extra detail (optional)"
  k = keys: desc: note: { inherit keys desc note; };

  sections = [
    { name = "Toggles"; note = "press again to switch back"; items = [
      (k [ "Super" "Alt" "G" ] "App grouping" "off: related apps stop joining one tab group")
      (k [ "Super" "U" ] "Urgent marking" "red border when IMVU, Steam chats… want attention")
      (k [ "Shift" "Print" ] "Screen recording" "or click the red dot in waybar to stop")
      (k [ "Right-click DND" ] "Do not disturb" "the DND icon in waybar; left-click shows history")
      (k [ "Click idle sliver" ] "Stay awake" "amber: no lock or screen-off")
      (k [ "Right-click idle sliver" ] "Game mode" "green: stay awake, GameMode on")
    ]; }
    { name = "Launch"; items = [
      (k [ "Super" "Return" ] "Kitty" "jumps to workspace 4 while app placement is on")
      (k [ "Super" "Shift" "Return" ] "Foot" "lighter terminal, no images; workspace 4 too")
      (k [ "Super" "E" ] "Thunar" "jumps to workspace 5 while app placement is on")
      (k [ "Super" "Alt" "E" ] "Yazi" "terminal file manager; workspace 5 too")
      (k [ "Ctrl" "Shift" "Esc" ] "Mission Center" "task manager")
      (k [ "Super" "R" ] "App launcher" "fuzzel")
      (k [ "Super" "Shift" "R" ] "Run a command" "wmenu-run")
      (k [ "Super" ";" ] "Emoji picker" "Enter types it, Shift+Enter copies it")
      (k [ "Super" "Shift" "A" ] "Audio menu" "outputs, mics, mute, noise filter, hide, rename")
      (k [ "Super" "Shift" "P" ] "Power menu" "profile, battery limit; or click the battery")
      (k [ "Super" "Alt" "P" ] "Layout menu" "master stack or dwindle, with or without app placement; or click the layout symbol")
      (k [ "Super" "/" ] "This list" "")
    ]; }
    { name = "Yazi"; note = "arrow keys work like h/j/k/l"; items = [
      (k [ "Enter" ] "Open" "goes into folders, opens files")
      (k [ "Shift" "Enter" ] "Open with…" "choose the app")
      (k [ "Space" ] "Select" "then copy, cut or delete them all")
      (k [ "Y" ] "Copy" "")
      (k [ "X" ] "Cut" "")
      (k [ "P" ] "Paste" "works in another yazi window too")
      (k [ "D" ] "To the trash" "Shift+D deletes for good")
      (k [ "A" ] "New file" "end the name with / for a folder")
      (k [ "R" ] "Rename" "")
      (k [ "." ] "Hidden files" "show or hide")
      (k [ "S" ] "Search names" "Shift+S searches inside files")
      (k [ "F" ] "Filter this folder" "")
      (k [ "Z" ] "Jump anywhere" "fuzzy search")
      (k [ "Q" ] "Quit" "")
      (k [ "F1" ] "Every key" "")
      (k [ "y in a terminal" ] "Yazi there" "quitting leaves the shell in the folder you were in")
    ]; }
    { name = "Windows"; items = [
      (k [ "Super" "Q" ] "Close window" "")
      (k [ "Super" "F" ] "Fullscreen" "floats Proton and Wine games first so they stay fullscreen")
      (k [ "Super" "V" ] "Float / tile" "")
      (k [ "Super" "Alt" "V" ] "Popout window" "small, bottom-right, on every workspace; again: back to the corner, then back to tiling")
      (k [ "Super" "S" ] "Split direction" "next window opens beside or below")
      (k [ "Super" "T" ] "Toggle split layout" "")
      (k [ "Super" "Ctrl" "K" ] "Make master" "focused window swaps with the master (the master: with the next)")
      (k [ "Super" "Ctrl" "J" ] "Rotate windows" "each moves one place on, the master to the end")
      (k [ "Super" "Shift" "Tab" ] "Window picker" "every window, grouped by workspace")
    ]; }
    { name = "Focus, move, resize"; note = "vim keys"; items = [
      (k [ "Super" "H/J/K/L" ] "Focus left / down / up / right" "")
      (k [ "Super" "Shift" "H/L" ] "Move window left / right" "")
      (k [ "Super" "Shift" "J/K" ] "Move window down / up" "steps out of a tab group")
      (k [ "Super" "Alt" "H/L" ] "Move the window edge left / right" "40px")
      (k [ "Super" "Alt" "K/J" ] "Move the window edge up / down" "40px")
    ]; }
    { name = "Tab groups"; note = "one left: back to a split (at once on Super+Q, 10s after moving out)"; items = [
      (k [ "Super" "G" ] "Group with neighbours" "all as tabs, or split a group back up in the layout")
      (k [ "Super" "Tab" ] "Next tab in the group" "wraps around")
      (k [ "Super" "Shift" "G" ] "Group as they are" "stacks and groups kept inside their tab; again: stacked, then back")
      (k [ "Super" "Shift" "Drag" ] "Move the whole group" "drag any window of it; the rest follow when you drop it")
      (k [ "Super" "Ctrl" "G" ] "Music and chats in one tab" "side by side in the music player's tab, from any tab; again: back out")
    ]; }
    { name = "Workspaces & monitors"; items = [
      (k [ "Super" "1-9" ] "Go to workspace" "again: back to the last one")
      (k [ "Super" "Shift" "1-9" ] "Send window to workspace" "")
      (k [ "Super" "Shift" ",/." ] "Move workspace to left / right monitor" "")
    ]; }
    { name = "App placement"; note = "unless turned off in the layout menu (Super+Alt+P)"; items = [
      (k [ "1" ] "LibreWolf, Brave, Firefox" "")
      (k [ "2" ] "Sonora, Spotifast, Signal, Vesktop" "")
      (k [ "3" ] "mpv" "")
      (k [ "4" ] "kitty, foot" "")
      (k [ "5" ] "Yazi, Thunar" "")
      (k [ "6" ] "qBittorrent" "")
      (k [ "7" ] "virt-manager" "")
    ]; }
    { name = "Screen"; items = [
      (k [ "Print" ] "Screenshot menu" "freezes the screen, then annotate, upload, copy, save")
      (k [ "Super" "Shift" "S" ] "Region to clipboard" "")
    ]; }
    { name = "Session"; items = [
      (k [ "Super" "Shift" "X" ] "Lock screen" "")
      (k [ "Super" "Shift" "E" ] "Session menu" "shut down, reboot, log out, suspend, lock")
      (k [ "Super" "Shift" "C" ] "Reload sway" "")
    ]; }
    { name = "msqu"; note = "timer, stopwatch, alarm, repeat, drink, countdown, clock, notes"; items = [
      (k [ "Super" "A" ] "msqu: quick utils" "start one, or pick from recents")
      (k [ "c xmas 25/12" ] "Countdown to a date" "in the menu; 25/12 19:30 for a time")
      (k [ "tz tokyo" ] "Add a world clock" "in the menu")
      (k [ "n shopping" ] "Open or start a note" "in the menu; a text file in Documents/notes, edited in nano")
      (k [ "Click a block" ] "Open msqu" "")
      (k [ "Right-click a block" ] "Its options" "pause, more time, hide, pin; on the one block: everything open")
      (k [ "Middle-click a block" ] "Cancel, stop or remove it" "")
      (k [ "Ctrl" "P" ] "Pin to the bar" "in the menu, with the bar set to one block")
      (k [ "Ctrl" "S" ] "Hide from the bar / show" "in the menu: countdown, clock")
    ]; }
    { name = "Media keys"; items = [
      (k [ "Vol +/-" ] "Volume" "with on-screen level")
      (k [ "Mute" ] "Mute output" "")
      (k [ "Bright +/-" ] "Brightness" "")
      (k [ "Play/Next/Prev" ] "Media control" "whatever is playing")
    ]; }
    { name = "Window picker"; note = "inside Super+Shift+Tab"; items = [
      (k [ "Enter" ] "Go to the window" "on a header: go to that workspace")
      (k [ "Shift" "Enter" ] "Actions" "bring here, float, scratchpad, close, force kill")
    ]; }
    { name = "Audio menu"; note = "inside Super+Shift+A"; items = [
      (k [ "Enter" ] "Make it the default" "audio moves with it; on the current mic: mute")
      (k [ "N" ] "Noise filter" "on a mic: RNNoise on or off, off by default")
      (k [ "R" ] "Rename" "X resets the name")
      (k [ "H" ] "Hide" "Enter on show hidden brings it back")
    ]; }
    { name = "Emoji picker"; note = "inside Super+;"; items = [
      (k [ "Enter" ] "Type it into the window" "")
      (k [ "Shift" "Enter" ] "Copy only" "")
    ]; }
    { name = "Waybar"; style = "cmd"; items = [
      (k [ "volume" ] "Click: mute" "right-click: pavucontrol")
      (k [ "network" ] "Click: nmtui" "right-click: Bluetooth")
      (k [ "battery" ] "Click: power menu" "")
      (k [ "clock" ] "Right-click: month / year" "scroll: change month")
      (k [ "dnd" ] "Click: history" "right-click: on / off")
      (k [ "birthday" ] "Click: coming up" "right-click: hide until next login; birthdays and [yearly] days in ~/.config/birthdays")
      (k [ "idle" ] "Click: stay awake on / off" "right-click: game mode")
      (k [ "rec" ] "Click: stop recording" "")
    ]; }
    { name = "nx commands"; note = "zsh"; style = "cmd"; items = [
      (k [ "nx" ] "Pick a command, with its options" "Tab: options · Enter runs it · nxrebuild, nxpull, nxpush, nxupdate still work")
    ] ++ map (c: k c.keys c.desc c.note) config.nx.sheet ++ [
      (k [ "fpup" ] "Update flatpaks" "")
      (k [ "v" ] "nvim" "")
    ]; }
  ];

  list = pkgs.writeText "shortcuts.json" (builtins.toJSON {
    colors = osConfig.theme.colors;
    inherit sections;
  });

  nxshortcuts = pkgs.buildGoModule {
    pname = "nxshortcuts";
    version = "1.0";
    src = ../pkgs/nxshortcuts;
    vendorHash = null;   # standard library only
    ldflags = [ "-s" "-w" "-X main.dataPath=${list}" ];
    meta.mainProgram = "nxshortcuts";
  };
in
{
  nx.tools.keys = nxshortcuts;

  # a layer-shell overlay, so it shows over fullscreen windows
  wayland.windowManager.sway.config.keybindings."Mod4+slash" =
    "exec kitty +kitten panel --edge=center-sized --layer=overlay --focus-policy=exclusive --columns=900px --lines=600px --app-id=nxshortcuts ${lib.getExe nxshortcuts} --frame";
}
