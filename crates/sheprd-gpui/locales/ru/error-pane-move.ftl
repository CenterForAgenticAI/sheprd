# Почему не удалось переместить панель или вкладку.

error-pane-move-unsupported-host = Для перемещения панелей нужна локальная сессия или SSH-хост; пользовательские сокетные endpoints не поддерживаются.
error-pane-move-development-session = Перемещение панелей недоступно для сеансов разработки (--dev).
# $id — ID панели, вкладки или рабочего пространства Herdr, в кавычках.
error-pane-move-invalid-id = ID Herdr { $id } нельзя передать в CLI herdr.
error-pane-move-unchanged-same-tab = Панель уже находится в этой вкладке.
error-pane-move-unchanged-zoomed-tab = Увеличенная вкладка не может отдать или принять панели. Выйдите из режима увеличения и попробуйте снова.
error-pane-move-unchanged-other = Herdr оставил панель на месте.
# $error — собственное сообщение Herdr.
error-pane-move-refused = Не удалось переместить панель: { $error }
error-pane-move-missing-cli = Не удалось переместить панель: CLI herdr не найден на этом хосте.
error-pane-move-script = Не удалось переместить панель: { $error }
error-pane-move-decode = Не удалось переместить панель: herdr вернул неожиданный вывод.
# $pane — ID панели Herdr.
error-pane-move-partial-tab-move = Не удалось переместить панель { $pane } в созданную вкладку: { $error }
error-pane-move-rename = Вкладка перемещена, но сохранить её имя не удалось: { $error }
