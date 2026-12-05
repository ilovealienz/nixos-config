{ ... }:
{
  home.sessionPath = [ "$HOME/.bin" ];

  programs.zsh = {
    enable = true;
    enableCompletion = true;
    autosuggestion.enable = true;
    syntaxHighlighting.enable = true;

    history = {
      size = 50000;
      save = 50000;
      ignoreDups = true;
      ignoreSpace = true;
      share = true;
    };

    shellAliases = {
      fpup = "flatpak update";
      v = "nvim";
    };

    initContent = ''
      # ── prompt (like robbyrussell) ──
      setopt PROMPT_SUBST

      git_prompt() {
        local ref dirty
        ref=$(git symbolic-ref --short HEAD 2>/dev/null) || return
        [[ -n $(git status --porcelain 2>/dev/null) ]] && dirty=' %F{yellow}✗%f'
        echo "%F{blue}git:(%F{red}''${ref}%F{blue})%f''${dirty} "
      }

      # user@host over SSH, and inside nix-shell / nix develop
      prompt_tags=
      [[ -n $SSH_CONNECTION ]] && prompt_tags+='%F{yellow}%n@%m%f '
      [[ -n $IN_NIX_SHELL ]] && prompt_tags+='%F{magenta}nix%f '

      # then ✦N when there are background jobs
      PROMPT="$prompt_tags"'%(?:%F{green}➜:%F{red}➜)%f %F{cyan}%c%f $(git_prompt)%(1j.%F{yellow}✦%j%f .)'

      # Up/Down: history entries starting with what's typed (as oh-my-zsh
      # does), in both cursor key modes
      autoload -U up-line-or-beginning-search down-line-or-beginning-search
      zle -N up-line-or-beginning-search
      zle -N down-line-or-beginning-search
      bindkey '^[[A' up-line-or-beginning-search '^[OA' up-line-or-beginning-search
      bindkey '^[[B' down-line-or-beginning-search '^[OB' down-line-or-beginning-search

      [[ -f ~/.aliases ]] && source ~/.aliases
    '';
  };
}
