# zsh completion for zhop. Needs compinit to have run before this is loaded.
_zhop() {
  local -a subcmds names

  if [[ "$words[CURRENT]" == -* ]]; then
    case "$words[2]" in
      add)  compadd -- --force --keep-symlinks ;;
      list) compadd -- --all --names --json --tag ;;
      sync) compadd -- --dry-run --prune ;;
    esac
    return
  fi

  if (( CURRENT == 2 )); then
    subcmds=(
      'add:Bookmark a directory'
      'rm:Remove a bookmark'
      'list:List bookmarks'
      'path:Print the directory of a bookmark'
      'go:Jump to a bookmark'
      'tag:Add tags to a bookmark'
      'untag:Remove tags from a bookmark'
      'archive:Hide a bookmark from list'
      'unarchive:Make an archived bookmark active'
      'sync:Sync symlinks into the hub directory'
      'doctor:Check for problems'
      'init:Print shell integration'
    )
    names=(${(f)"$(command zhop list --names 2>/dev/null)"})
    _describe -t commands 'command' subcmds
    compadd -a names
    return
  fi

  case "$words[2]" in
    go|path|archive)
      if (( CURRENT == 3 )); then
        names=(${(f)"$(command zhop list --names 2>/dev/null)"})
        compadd -a names
      fi
      ;;
    rm|tag|untag|unarchive)
      if (( CURRENT == 3 )); then
        names=(${(f)"$(command zhop list --all --names 2>/dev/null)"})
        compadd -a names
      fi
      ;;
    init)
      (( CURRENT == 3 )) && compadd zsh bash
      ;;
    add)
      (( CURRENT == 4 )) && _files -/
      ;;
  esac
}

if (( $+functions[compdef] )); then
  compdef _zhop zhop
fi