# Строка поиска главного окна, режим копирования и копирование выделения
# из панели. $error объясняет причину сбоя словами самой ошибки.

# Счётчик рядом с поиском: ничего не найдено, $current из $total или
# найдено $total, когда текущее совпадение не выбрано.
window-find-no-results = Нет результатов
window-find-match = { $current } из { $total }
window-find-found = Найдено: { $total }

## Строка поиска

window-find-placeholder = Поиск
window-find-needs-newer = Для поиска нужен более новый демон Herdr
window-find-scroll-failed = Прокрутка не отправлена: { $error }

## Режим копирования

window-find-copy-mode = Режим копирования
# $search — маркер поиска, запрос и счётчик, например «/error 3 of 17».
window-find-copy-mode-search = Режим копирования  { $search }
window-find-copy-search-placeholder = Поиск
window-find-copy-mode-needs-newer = Для режима копирования нужен более новый демон Herdr
window-find-copy-search-needs-newer = Для поиска в режиме копирования нужен более новый демон Herdr
# $request — «motion» (перемещение курсора копирования) или «search».
window-find-copy-request-not-sent =
    { $request ->
        [motion] Движение в режиме копирования не отправлено: { $error }
       *[search] Поиск в режиме копирования не отправлен: { $error }
    }
window-find-copy-request-failed = Запрос режима копирования не выполнен: { $error }
window-find-copy-scroll-failed = Прокрутка не отправлена: { $error }

## Копирование выделения

# Всплывающее сообщение после копирования выделения, если уведомление о буфере включено.
window-find-copied = скопировано в буфер обмена
window-find-selection-not-copied = Выделение не скопировано: { $error }
window-find-selection-scroll-failed = Прокрутка не отправлена: { $error }
