# Ошибки чтения или записи wire-протокола демона: frame — это одно
# сообщение в соединении, surface — содержимое экрана панели, а
# patch или delta его обновляет. $error — диагностическое сообщение декодера.

error-protocol-cell-count = количество ячеек не соответствует размерам frame
error-protocol-clipboard-image-extension = неподдерживаемое расширение изображения буфера обмена
error-protocol-clipboard-image-size = изображение буфера обмена должно занимать от 1 байта до 16 МиБ
error-protocol-clipboard-image-target = цель изображения буфера обмена должна занимать от 1 до 1024 байт
error-protocol-cursor-bounds = курсор находится вне frame
error-protocol-decode = не удалось декодировать frame: { $error }
error-protocol-delta-grid-limit = сетка delta поверхности превышает допустимые пределы
error-protocol-delta-metadata-cells = метаданные delta поверхности содержат ячейки
error-protocol-delta-popup = обновление popup в delta поверхности не соответствует своему popup
error-protocol-delta-span = диапазон delta поверхности выходит за пределы сетки, не отсортирован или превышает бюджет
error-protocol-empty-frame = пустой frame
error-protocol-encode = не удалось закодировать frame: { $error }
error-protocol-encoding-json = некорректный JSON кодировки поверхности: { $error }
error-protocol-encoding-limit = кодировка поверхности превышает лимит frame
error-protocol-encoding-payload = некорректные данные кодировки поверхности: { $error }
error-protocol-frame-limit = frame превышает лимит
error-protocol-hyperlink-index = некорректный индекс гиперссылки
error-protocol-io = ошибка ввода-вывода протокола: { $error }
error-protocol-patch-cursor-bounds = курсор patch находится вне frame
error-protocol-patch-geometry = patch поверхности изменил геометрию панели
error-protocol-patch-identity = несовпадение идентичности patch поверхности
error-protocol-patch-row-bounds = строка patch поверхности находится вне frame
error-protocol-scroll-bounds = область прокрутки поверхности находится вне frame или пересекается с другой
error-protocol-scroll-count = у прокрутки поверхности некорректное количество строк
error-protocol-scroll-payload = прокрутка поверхности не содержит pane patch
error-protocol-scroll-truncated = прокрутка поверхности обрезана
error-protocol-surface-baseline = обновление поверхности не соответствует её базовому состоянию
error-protocol-trailing-bytes = лишние байты в конце frame
