# Почему не удалось прочитать буфер обмена для вставки.

error-clipboard-changed = Буфер обмена изменился во время чтения. Попробуйте вставить снова.
error-clipboard-encoding = Текст буфера обмена не является корректным UTF-8.
error-clipboard-process = Не удалось прочитать буфер обмена; в Linux установите wl-clipboard для Wayland или xclip для X11.
# $limit — количество байт.
error-clipboard-size = Содержимое буфера обмена превышает предел в { $limit } байт.
error-clipboard-timeout = Получение буфера обмена истекло по времени.
error-clipboard-unsupported = Удалённое получение буфера обмена не поддерживается на этой платформе.

# Только macOS: вспомогательный процесс, который Sheprd запускает для чтения pasteboard.
# $status — как завершился помощник, словами системы.
error-clipboard-macos-exited = Считыватель буфера обмена macOS завершился неудачей ({ $status }). Попробуйте вставить снова.
error-clipboard-macos-missing = Приложение Sheprd было удалено или заменено с момента запуска, поэтому оно не может прочитать буфер обмена. Перезапустите Sheprd, чтобы вставить.
error-clipboard-macos-process = Не удалось запустить считыватель буфера обмена macOS
error-clipboard-macos-response = Считыватель буфера обмена macOS вернул недопустимый ответ
error-clipboard-macos-text-encoding = Текст буфера обмена не является корректным UTF-8.
