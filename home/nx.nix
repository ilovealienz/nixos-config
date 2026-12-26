# The nx commands: `nx` (../pkgs/nx/) is a menu of them, `nx <name> [args]`
# runs one directly. One script each in ../scripts/nx/, checked with
# shellcheck when built, listed with the programs each needs beyond the
# system's (sudo, git, nix, nh, iptables...). Only nx, nxgs and the daily
# four (nxrebuild, nxupdate, nxpull, nxpush) are on PATH; the list below
# also fills the shortcuts sheet (shortcuts.nix).
{ config, pkgs, lib, osConfig, ... }:
let
  nx = name: deps: pkgs.writeShellApplication {
    inherit name;
    runtimeInputs = deps;
    text = builtins.readFile ../scripts/nx/${name}.sh;
  };

  # the theme's colours, for nx, nxedit and nxgs
  colors = pkgs.writeText "nx-colors.json" (builtins.toJSON osConfig.theme.colors);

  # nx, nxedit and nxgs (../pkgs/<name>), with the code they share in ../pkgs/nxtui
  tui = name: pkgs.rustPlatform.buildRustPackage {
    pname = name;
    version = "1.0.0";
    src = lib.fileset.toSource {
      root = ../pkgs;
      fileset = lib.fileset.unions [ ../pkgs/${name} ../pkgs/nxtui ];
    };
    sourceRoot = "source/${name}";
    cargoLock.lockFile = ../pkgs/${name}/Cargo.lock;
  };

  nxeditBin = tui "nxedit";
  # bat for the preview (a theme change only rebuilds this wrapper)
  nxedit = pkgs.runCommand "nxedit" {
    nativeBuildInputs = [ pkgs.makeBinaryWrapper ];
    meta.mainProgram = "nxedit";
  } ''
    makeWrapper ${nxeditBin}/bin/nxedit $out/bin/nxedit \
      --add-flags "--colors ${colors}" \
      --prefix PATH : ${lib.makeBinPath [ pkgs.bat ]}
  '';

  # games and apps in gamescope at a set size (../pkgs/nxgs/)
  nxgsBin = tui "nxgs";
  nxgs = pkgs.runCommand "nxgs" {
    nativeBuildInputs = [ pkgs.makeBinaryWrapper ];
    meta.mainProgram = "nxgs";
  } ''
    makeWrapper ${nxgsBin}/bin/nxgs $out/bin/nxgs \
      --add-flags "--colors ${colors}" \
      --prefix PATH : ${lib.makeBinPath [ pkgs.wl-clipboard pkgs.util-linux ]}
  '';

  inherit (config.nx) tools;

  # the ones others call by name get passed along
  # each starts with nxown, then runs git and nix as you
  nxown = nx "nxown" [ pkgs.findutils ];
  nxrebuild = nx "nxrebuild" [ pkgs.diffutils nxown ];
  nxcheck = nx "nxcheck" [ pkgs.coreutils pkgs.gnused pkgs.gnugrep pkgs.gawk ];
  nxcache = nx "nxcache" [ ];
  nxsearch = nx "nxsearch" [ pkgs.nix-search-tv pkgs.fzf pkgs.gnused ];
  nxupdate = nx "nxupdate" [ pkgs.procps pkgs.jq nxown nxrebuild tools.steam-rpc-games ];
  nxpush = nx "nxpush" [ nxown nxcheck nxcache tools.secrets ];
  nxpull = nx "nxpull" [ nxown nxrebuild tools.secrets ];

  flag = value: desc: { kind = "flag"; inherit value desc; };
  text = label: attrs: { kind = "text"; inherit label; } // attrs;
  choice = label: options: { kind = "choice"; inherit label options; };
  option = label: value: desc: { inherit label value desc; };

  groups = [
    { name = "daily"; commands = [
      { name = "rebuild"; bin = nxrebuild; desc = "Rebuild and switch"; note = "shows what changed"; }
      { name = "update"; bin = nxupdate; desc = "Newest packages, rebuild, then flatpaks";
        note = "a bar block shows once it's 2 weeks old"; }
      { name = "pull"; bin = nxpull; desc = "Pull the config from GitHub, then rebuild";
        note = "drops an unpushed local flake.lock first"; }
      { name = "push"; bin = nxpush; desc = "Check every host, commit and push";
        note = "never commits the generic host's hardware config";
        fields = [
          (flag "--no-check" "skip checking every host first")
          (text "message" { placeholder = "update"; })
        ]; }
    ]; }
    { name = "upkeep"; commands = [
      { name = "check"; bin = nxcheck; desc = "Check every host still builds";
        note = "evaluates every host without building; shows warnings too"; }
      { name = "clean"; bin = nx "nxclean" [ ]; desc = "Remove old generations, keep 3";
        confirm = "remove all but the last 3 generations?"; }
      { name = "cache"; bin = nxcache; desc = "Upload pc's own builds to the cache";
        note = "push does it on pc; the other hosts download them"; }
      { name = "apps"; bin = tools.apps; desc = "Update the apps in ~/.bin";
        note = "uwuplsplay, stremio-cliuwu, zipline-upload; also checked daily"; }
    ]; }
    { name = "setup"; commands = [
      { name = "host"; bin = nx "nxnewhost" [ pkgs.pciutils pkgs.util-linux pkgs.jq pkgs.gnutar pkgs.gzip
          pkgs.gawk pkgs.gnused pkgs.gnugrep pkgs.coreutils nxown nxcheck nxpush ];
        desc = "Make a generic machine a host of its own";
        usage = " <name> | --dry [<name>] | --import <file>";
        fields = [
          (choice "do" [
            (option "show" "--dry" "only print what it finds and would write")
            ((option "make" "" "write it, check every host and switch to it")
              // { confirm = "make this machine its own host and switch to it?"; })
            (option "import" "--import" "add a host packed on a machine without GitHub")
          ])
          (text "name" { when = [ "--dry" "" ]; required = [ "" ]; placeholder = "e.g. x1carbon"; })
          (text "file" { when = [ "--import" ]; required = [ "--import" ]; })
        ]; }
      { name = "autostart"; bin = nx "nxautostart" [ pkgs.coreutils pkgs.gnused pkgs.gnugrep pkgs.gawk pkgs.fuzzel ];
        desc = "Apps started at login on this machine";
        usage = " [add|delay|rm [app [seconds]]]";
        note = "without an app, add, delay and rm pick in fuzzel";
        fields = [
          (choice "do" [
            (option "list" "" "what starts, with each delay")
            (option "add" "add" "start an app at login")
            (option "delay" "delay" "change an app's delay")
            (option "rm" "rm" "stop starting an app")
          ])
          (text "app" { when = [ "add" "delay" "rm" ]; placeholder = "pick in fuzzel"; })
          (text "seconds" { when = [ "add" "delay" ]; placeholder = "add: 5, delay: pick"; })
        ]; }
      { name = "display"; bin = nx "nxdisplay" [ pkgs.nwg-displays pkgs.util-linux pkgs.jq ];
        desc = "Arrange displays for this session";
        note = "keep a layout in the host's monitors.nix"; }
      { name = "secrets"; bin = tools.secrets; desc = "The weather key and birthdays";
        usage = " unpack [--replace] | pack | rekey | init";
        note = "asks for the passphrase (Bitwarden) once per machine; push and pull keep them in sync";
        fields = [
          (choice "do" [
            (option "unpack" "unpack" "put the repo's copies in place, keeping local edits")
            (option "replace" "unpack --replace" "put the repo's copies over yours")
            (option "pack" "pack" "encrypt this machine's copies into the repo")
            ((option "rekey" "rekey" "new key and passphrase, if it's forgotten or leaked")
              // { confirm = "make a new key and passphrase?"; })
            (option "init" "init" "set up (once)")
          ])
        ]; }
      { name = "port"; bin = nx "nxport" [ ]; desc = "Open or close a firewall port";
        note = "tcp and udp, until the next rebuild or reboot";
        fields = [
          (text "port" { required = true; placeholder = "8080"; })
          (flag "close" "close it instead")
        ]; }
    ]; }
    { name = "tools"; commands = [
      { name = "search"; bin = nx "nxsrun" [ nxsearch ]; desc = "Search nixpkgs and run the pick";
        fields = [ (text "query" { }) ]; }
      { name = "run"; bin = nx "nxrun" [ ]; desc = "Run a package without installing it";
        usage = " <package> [args]";
        fields = [ (text "package" { required = true; split = true; placeholder = "package [args]"; }) ]; }
      { name = "edit"; bin = nxedit; desc = "Browse and edit the config";
        note = "type to filter · Enter edit · ^R rebuild · ^A stage · ^D diff · Tab tree/list"; }
      { name = "theme"; bin = tools.theme; desc = "Colours, icons and wallpaper, with a preview";
        note = "theme-edit; saves your choice, nxrebuild applies it"; }
      { name = "gs"; bin = nxgs; desc = "Games and apps in gamescope";
        note = "saved sizes per game · copies Steam and GE-Proton Wayland launch options · ? for when to use what"; }
      { name = "audio"; bin = nx "nxaudio" [ pkgs.alsa-utils ]; desc = "alsamixer, saved on exit";
        fields = [ (text "options" { split = true; placeholder = "-c 0"; }) ]; }
      { name = "wine"; bin = nx "nxwineaudiofix" [ pkgs.coreutils pkgs.gnused ];
        desc = "A Bottles bottle's Wine audio driver";
        note = "switches between PulseAudio and ALSA";
        fields = [ (text "bottle" { placeholder = "pick"; }) ]; }
      { name = "keys"; bin = tools.keys; desc = "Keyboard shortcuts and commands"; note = "Super+/"; }
      { name = "guide"; bin = tools.guide; desc = "Getting started with this config";
        note = "opens in the browser, in the theme's colours"; }
    ]; }
  ];

  # what the menu reads: each command's program as a store path
  manifest = pkgs.writeText "nx-commands.json" (builtins.toJSON (map (g: g // {
    commands = map (c: removeAttrs c [ "bin" ] // { program = lib.getExe c.bin; }) g.commands;
  }) groups));

  nxBin = tui "nx";
  nxMenu = pkgs.runCommand "nx" {
    nativeBuildInputs = [ pkgs.makeBinaryWrapper ];
    meta.mainProgram = "nx";
  } ''
    makeWrapper ${nxBin}/bin/nx $out/bin/nx \
      --add-flags "--commands ${manifest} --colors ${colors}"
  '';

  # the sheet's lines: nx push [--no-check] [message]
  usage = c: c.usage or (lib.concatMapStrings (f:
    if f.kind == "flag" then " [${f.value}]"
    else if f.kind == "choice" then " ${lib.concatMapStringsSep "|" (o: if o.value == "" then "<name>" else o.value)
      (builtins.filter (o: !(lib.hasInfix " " o.value)) f.options)}"
    else if f.required or false == true then " <${f.label}>"
    else if f ? when then ""
    else " [${f.label}]") (c.fields or [ ]));
in
{
  options.nx = {
    tools = lib.mkOption {
      type = lib.types.attrsOf lib.types.package;
      default = { };
      description = "Programs other modules hand to the nx menu and its scripts";
    };
    sheet = lib.mkOption {
      type = lib.types.listOf lib.types.attrs;
      readOnly = true;
      description = "The nx commands for the shortcuts sheet";
    };
  };

  config = {
    # nxgs too: its app copies and Steam launch options call it
    home.packages = [ nxMenu nxrebuild nxupdate nxpull nxpush nxgs ];

    # a usage too long for the sheet's key column goes in the note
    nx.sheet = lib.concatMap (g: map (c:
      let
        line = "nx ${c.name}${usage c}";
        fits = builtins.stringLength line <= 28;
      in {
        keys = [ (if fits then line else "nx ${c.name}") ];
        inherit (c) desc;
        note = lib.concatStringsSep " · " (builtins.filter (s: s != "")
          [ (if fits then "" else lib.removePrefix " " (usage c)) (c.note or "") ]);
      }) g.commands) groups;

    # nx <Tab>: the commands with what they do (files after the name)
    programs.zsh.initContent = ''
      _nx() {
        if (( CURRENT == 2 )); then
          local -a c; c=("''${(@f)$(nx --complete)}"); _describe 'nx command' c
        else
          _files
        fi
      }
      compdef _nx nx

      # an old name (nxnewhost...) says what it's called now
      command_not_found_handler() {
        if [[ $1 == nx?* ]]; then nx "$1"; else print -u2 "zsh: command not found: $1"; fi
        return 127
      }
    '';
  };
}
