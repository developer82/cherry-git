# Cherry Git shell integration for zsh (installed as .zshrc in the directory
# Cherry Git sets as ZDOTDIR). Runs the user's .zshrc, gives ZDOTDIR back to
# the user, then reports the prompt cycle with OSC 133 marks:
#   A prompt starts, B typed input starts (both inside PS1, so redrawn
#   prompts repeat them), C a command starts, D;<code> it finished.
ZDOTDIR=${CHERRY_GIT_USER_ZDOTDIR:-$HOME}
if [[ -r "$ZDOTDIR/.zshrc" ]]; then
  builtin source "$ZDOTDIR/.zshrc"
fi
CHERRY_GIT_USER_ZDOTDIR=$ZDOTDIR
if [[ "$ZDOTDIR" == "$HOME" ]]; then
  builtin unset ZDOTDIR
fi

if [[ -o interactive && -z "$__cherry_git_loaded" ]]; then
  __cherry_git_loaded=1
  __cherry_git_ran=0

  # Runs first, so $? is still the command's status.
  __cherry_git_status() {
    local code=$?
    if (( __cherry_git_ran )); then
      builtin printf '\e]133;D;%s\a' "$code"
      __cherry_git_ran=0
    fi
  }

  # Runs last, after themes have built this prompt.
  __cherry_git_mark_prompt() {
    if [[ "$PS1" != *$'\e]133;A'* ]]; then
      PS1=$'%{\e]133;A\a%}'"$PS1"$'%{\e]133;B\a%}'
    fi
  }

  __cherry_git_preexec() {
    builtin printf '\e]133;C\a'
    __cherry_git_ran=1
  }

  precmd_functions=(__cherry_git_status $precmd_functions __cherry_git_mark_prompt)
  preexec_functions+=(__cherry_git_preexec)
fi
