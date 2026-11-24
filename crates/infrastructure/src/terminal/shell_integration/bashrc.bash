# Cherry Git shell integration for bash (started with --init-file). Runs the
# login startup files like a login shell would, then reports the prompt
# cycle with OSC 133 marks:
#   A prompt starts, B typed input starts (both inside PS1, so redrawn
#   prompts repeat them), C a command starts, D;<code> it finished.
if [ -z "$__cherry_git_loaded" ]; then
  __cherry_git_loaded=1

  if [ -r /etc/profile ]; then . /etc/profile; fi
  if [ -r "$HOME/.bash_profile" ]; then . "$HOME/.bash_profile"
  elif [ -r "$HOME/.bash_login" ]; then . "$HOME/.bash_login"
  elif [ -r "$HOME/.profile" ]; then . "$HOME/.profile"
  fi

  __cherry_git_ran=0
  __cherry_git_in_prompt=0

  # First in PROMPT_COMMAND, so $? is still the command's status.
  __cherry_git_status() {
    local code=$?
    __cherry_git_in_prompt=1
    if [ "$__cherry_git_ran" = 1 ]; then
      builtin printf '\033]133;D;%s\007' "$code"
      __cherry_git_ran=0
    fi
  }

  # Last in PROMPT_COMMAND, after other commands have built this prompt.
  __cherry_git_mark_prompt() {
    case "$PS1" in
      *'133;A'*) ;;
      *) PS1='\[\033]133;A\007\]'"$PS1"'\[\033]133;B\007\]' ;;
    esac
    __cherry_git_in_prompt=0
  }

  # DEBUG trap: runs before every simple command.
  __cherry_git_preexec() {
    case "$BASH_COMMAND" in __cherry_git_*) return ;; esac
    if [ "$__cherry_git_in_prompt" = 1 ] || [ "$__cherry_git_ran" = 1 ]; then return; fi
    if [ -n "$COMP_LINE" ]; then return; fi
    __cherry_git_ran=1
    builtin printf '\033]133;C\007'
  }

  PROMPT_COMMAND="__cherry_git_status${PROMPT_COMMAND:+; $PROMPT_COMMAND}; __cherry_git_mark_prompt"
  trap '__cherry_git_preexec' DEBUG
fi
