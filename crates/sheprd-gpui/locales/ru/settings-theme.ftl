# Settings > Theme: appearance, the theme browser, the window backdrop, and
# terminal padding. Row titles are in settings.ftl; theme names are data.

settings-theme-section-mode = Режим
settings-theme-section-themes = Темы
settings-theme-section-window = Окно
settings-theme-section-padding = Отступы терминала
settings-theme-light = Светлая
settings-theme-dark = Тёмная
settings-theme-system = Системная
settings-theme-mode-hint = Светлая, тёмная или как в системе. Выберите тему ниже, чтобы изменить.
# $light and $dark are theme names.
settings-theme-side-hint = Какую сторону пары меняют темы ниже. Светлая: { $light } · Тёмная: { $dark }
# Shown for the theme value that uses Herdr's own theme.
settings-theme-follow-herdr = Как в Herdr
settings-theme-library-all = Все
settings-theme-library-ghostty = Ghostty
settings-theme-library-herdr = Herdr
settings-theme-library-read-only = Темы Herdr на этой платформе только для чтения.
settings-theme-read-only = Темы Herdr на этой платформе только для чтения. Выберите «Это приложение» или «Как в Herdr».
settings-theme-open-file = Открыть файл темы
settings-theme-search-placeholder = Поиск тем…
settings-theme-count =
    { $total ->
        [one] { $shown } из { $total } темы
        [few] { $shown } из { $total } тем
       *[other] { $shown } из { $total } тем
    }
settings-theme-count-discovering =
    { $total ->
        [one] { $shown } из { $total } темы / поиск установленных тем…
        [few] { $shown } из { $total } тем / поиск установленных тем…
       *[other] { $shown } из { $total } тем / поиск установленных тем…
    }
settings-theme-empty = Подходящих тем нет. Попробуйте более короткий поиск.

## Where a theme card's theme comes from, and whether it is drafted or saved.

settings-theme-kind-herdr = Herdr
settings-theme-kind-built-in = Встроенная
settings-theme-kind-file = Файл
settings-theme-kind-ghostty = Ghostty
# $source is one of the settings-theme-kind- messages.
settings-theme-card-draft = { $source } / Черновик
settings-theme-card-saved = { $source } / Сохранено
settings-theme-thumbnail-unavailable = Недоступно
settings-theme-thumbnail-loading = Загрузка…
settings-theme-catalog-error = Обнаружение каталога не удалось: { $error }. Встроенные остаются доступными.
settings-theme-retry-catalog = Повторить обнаружение
settings-theme-preview-error = Предпросмотр недоступен: { $error }. Сохраняется последний действительный предпросмотр.
settings-theme-retry-preview = Повторить предпросмотр
settings-theme-error-load = Загрузка темы: { $error }

## The window backdrop.

settings-theme-backdrop-solid = Сплошной
settings-theme-backdrop-translucent = Полупрозрачный
settings-theme-backdrop-picture = Изображение
settings-theme-backdrop-solid-hint = Окно рисуется как обычно.
settings-theme-backdrop-translucent-hint = Цвета, которые выбирает программа, всплывающие окна и диалоги остаются непрозрачными.
settings-theme-backdrop-picture-hint = Окно остаётся непрозрачным поверх изображения; меньшая непрозрачность показывает больше.
settings-theme-backdrop-blur = Размытие сзади
settings-theme-backdrop-mica = Mica
settings-theme-backdrop-mica-hint = Mica окрашивает окно обоями, а не окнами позади.
settings-theme-backdrop-change = Изменить
settings-theme-backdrop-remove = Удалить
# The button of the file chooser that picks a picture.
settings-theme-backdrop-choose = Выбрать
settings-theme-backdrop-opacity = Непрозрачность фона
settings-theme-backdrop-percent = { $percent }%

## Terminal padding.

settings-theme-padding-left-hint = Рядом с боковой панелью. Устаревший sidebar_gap используется, пока не задано.
