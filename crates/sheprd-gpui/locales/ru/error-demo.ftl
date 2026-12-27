# Демо-режим: второе приложение с выдуманными проектами и агентами.

# $path — папка.
error-demo-already-running = Демо уже запущено в { $path }
# $error — текст системы.
error-demo-core = Не удалось запустить выдуманное ядро демо: { $error }
error-demo-declined = Телефон не одобрен
# $status — как завершился процесс; $log — файл с его выводом.
error-demo-exited = Демо-приложение завершилось при запуске ({ $status }); см. { $log }
# $error — текст системы.
error-demo-io = Не удалось подготовить профиль демо: { $error }
error-demo-no-daemon = Демон удалённого управления не находится рядом с Sheprd, поэтому телефон не увидит демо
error-demo-no-phone = На телефонах не показано запущенное демо; запустите его командой sheprd demo start --phone
error-demo-no-state = Нет папки состояния: задайте HOME или XDG_STATE_HOME
error-demo-not-claimed = Телефон не принял ссылку сопряжения вовремя
# $error — текст демона или системы.
error-demo-pair = Демон телефона демо отклонил: { $error }
error-demo-not-running = Демо не запущено
# $path — папка.
error-demo-profile = { $path } не профиль демо, созданный Sheprd
# $error — текст системы.
error-demo-quit = Не удалось попросить демо завершиться: { $error }
error-demo-unsupported = Демо пока недоступно на этой платформе
# $log — файл с выводом демо-приложения.
error-demo-start-timeout = Демо-приложение не ответило вовремя; см. { $log }
