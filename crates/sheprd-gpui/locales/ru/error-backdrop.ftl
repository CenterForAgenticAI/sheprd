# Фоновая картинка окна. backdrop.opacity и backdrop.image — ключи конфига.
# $path — файл картинки; $error — текст системы или декодера изображений.

error-backdrop-decode = Не удалось декодировать фоновую картинку { $path }: { $error }
error-backdrop-empty-image = backdrop.image не должен быть пустым
error-backdrop-image-path-encoding = backdrop.image должен быть путём UTF-8
error-backdrop-not-a-file = Фоновая картинка { $path } не является обычным файлом
error-backdrop-opacity = backdrop.opacity должен быть конечным числом от 0 до 1
error-backdrop-read = Не удалось прочитать фоновую картинку { $path }: { $error }
error-backdrop-relative-image = backdrop.image должен быть абсолютным путём или начинаться с ~/
# $limit — размер в байтах.
error-backdrop-too-large = Фоновая картинка { $path } превышает предел в { $limit } байт
