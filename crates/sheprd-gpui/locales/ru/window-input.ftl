# Что главное окно сообщает о вводе, который не удалось доставить панели:
# нажатые клавиши, мышь, вставки, перетащенные файлы и изображения, а также
# копирование файла на устройство SSH, которое запускает drop или paste.
# Большинство показывается в строке состояния; $error объясняет причину.

# Имя области терминала для экранных дикторов.
window-input-terminal = Терминал

## Нажатые клавиши и удерживаемый ввод

window-input-failed = Ввод не отправлен: { $error }
window-input-not-connected = Нет подключения: ввод не отправлен
# Окно удерживает ввод, пока панель перерисовывается; буфер удержания заполнен.
window-input-stopped = Ввод не отправлен: терминал перестал обновляться
window-input-focus-changed = Ввод не отправлен: фокус изменился до доставки
window-input-still-copying = Ввод не отправлен: файлы ещё копируются
window-input-refused = Ввод не отправлен
# Удерживаемый ввод отброшен после того, который не ушёл. $reason — одна из
# строк выше или другая ошибка; $count — сколько было отброшено после неё.
window-input-discarded =
    { $count ->
        [one] { $reason } (отброшен { $count } удерживаемый ввод)
        [few] { $reason } (отброшено { $count } удерживаемых ввода)
       *[other] { $reason } (отброшено { $count } удерживаемых вводов)
    }
window-input-accessibility-failed = Ввод специальных возможностей не отправлен: { $error }

## Мышь

window-input-wheel-failed = Ввод колёсика не отправлен: { $error }
window-input-mouse-failed = Ввод мыши не отправлен: { $error }
window-input-mouse-release-failed = Отпускание кнопки мыши не отправлено: { $error }
window-input-scroll-failed = Прокрутка не отправлена: { $error }
window-input-pane-resize-failed = Изменение размера панели не отправлено: { $error }

## Вставки, перетаскивание файлов и изображения

window-input-paste-menu = Вставка не отправлена: открыто меню
window-input-paste-focus = Вставка не отправлена: окно получало фокус
window-input-files-menu = Файлы не вставлены: открыто меню
window-input-files-nowhere = Файлы не вставлены: под точкой перетаскивания ничего нет
window-input-files-cloud = Файлы не вставлены: перетаскивание файлов на облачные устройства пока не поддерживается.
window-input-files-busy = Файлы не вставлены: выполняется другое копирование
window-input-files-failed = Файлы не вставлены: { $error }
# Вставленное или перетащенное изображение, либо вставка, буфер обмена которой
# читается в фоне, которую не удалось подготовить или отправить. $kind — "image" или "paste".
window-input-prepared-failed =
    { $kind ->
        [image] Изображение не отправлено: { $error }
       *[paste] Вставка не отправлена: { $error }
    }
# Заголовок и текст уведомления о той же ошибке.
window-input-prepared-discarded =
    { $kind ->
        [image] Изображение отброшено
       *[paste] Вставка отброшена
    }
window-input-prepared-discarded-body = { $error } Ничего не было загружено или вставлено.
window-input-image-resized = Изображение уменьшено для загрузки
window-input-image-resized-body = Изображение было перекодировано или уменьшено до 16 МиБ или меньше и поставлено в очередь на загрузку. Оригинал не изменён.

## Копирование перетащенных файлов на устройство SSH

# Что копируется: имя одного файла, или это, если имени нет, или количество.
window-input-copy-file = Файл
window-input-copy-files =
    { $count ->
        [one] { $count } файл
        [few] { $count } файла
       *[other] { $count } файлов
    }
window-input-copying = Копирование...
window-input-copy-finishing = Завершение копирования...
window-input-copy-cancelling = Отмена...
# Кнопка карточки и её подпись после нажатия.
window-input-copy-cancel = Отменить
window-input-copy-cancel-pressed = Отменяется
# $sent и $total — размеры, как их форматирует window-input-size; $percent — целое число.
window-input-copy-progress = { $sent } / { $total } ({ $percent }%)
# Размер в байтах: $value имеет не более одного десятичного знака, а $unit — b, kib,
# mib, gib, tib, pib или eib (двоичные кратные).
window-input-size =
    { $unit ->
        [kib] { $value } КиБ
        [mib] { $value } МиБ
        [gib] { $value } ГиБ
        [tib] { $value } ТиБ
        [pib] { $value } ПиБ
        [eib] { $value } ЭиБ
       *[b] { $value } Б
    }
# Уведомления по завершении копирования. $device — имя устройства, куда ушли файлы.
window-input-copy-not-started = Копирование не начато
window-input-copy-not-started-body = Другое копирование файлов ещё выполняется. Отмените его или дождитесь завершения.
window-input-copy-complete = Копирование завершено
window-input-copy-complete-body = Пути удалённых файлов вставлены. Файлы остаются во временном каталоге на удалённой стороне, пока их не удалить.
window-input-copy-cancelled = Копирование отменено
window-input-copy-failed = Копирование не удалось
window-input-cleanup-failed = Не удалось очистить удалённые временные файлы
window-input-cleanup-failed-body = Путь не был вставлен. Временные файлы могут остаться на исходном хосте ({ $device }).

## Другие жесты

# Перетаскивание вкладки в другое место на полоске.
window-input-tab-move-failed = Перемещение вкладки не отправлено: { $error }
# Щелчок по ссылке, обработчик которой не смог её открыть.
window-input-link-failed = Не удалось обработать ссылку: { $error }
# Окно изменило размер, и размер панели не удалось отправить.
window-input-resize-failed = Изменение размера: { $error }
