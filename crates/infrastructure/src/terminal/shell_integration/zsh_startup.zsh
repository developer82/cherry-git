# Cherry Git shell integration: runs one of the user's zsh startup files.
# Installed as .zshenv, .zprofile, and .zlogin in the directory Cherry Git
# sets as ZDOTDIR; @FILE@ is replaced with the file's name. The user's own
# file runs with ZDOTDIR set to the user's directory, and any change it
# makes to ZDOTDIR is remembered for the next file.
__cherry_git_zdotdir=$ZDOTDIR
ZDOTDIR=${CHERRY_GIT_USER_ZDOTDIR:-$HOME}
if [[ -r "$ZDOTDIR/@FILE@" ]]; then
  builtin source "$ZDOTDIR/@FILE@"
fi
CHERRY_GIT_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__cherry_git_zdotdir
builtin unset __cherry_git_zdotdir
