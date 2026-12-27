# Почему агент не дал имени в диалоге переименования.

# $agent — агент, к которому обратились, например Claude или Codex.
# $error — собственное сообщение herdr-core.
error-naming-core = Невозможно связаться с herdr-core: { $error }
error-naming-empty = Здесь ещё ничего не сказано и не показано
# $agent — агент, запущенный первым, например Codex; $error — почему Claude, запущенный после него, тоже не дал имени.
error-naming-gone = Агент ушёл до того, как ответил
# $agent — агент, к которому обратились.
error-naming-no-name = { $agent } не предложил имени
# $error — собственное сообщение хоста.
error-naming-script = Herdr не смог связаться с панелью: { $error }
# $agent — агент, к которому обратились.
error-naming-timed-out = { $agent } не ответил вовремя
