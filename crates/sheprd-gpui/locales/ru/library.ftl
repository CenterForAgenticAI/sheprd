# Библиотека: картинки, живые страницы, файлы и ссылки, отправленные в каждом
# чате, на этом компьютере и на тех, к которым он подключён. Подписи, имена
# файлов, адреса и названия чатов, компьютеров и репозиториев показываются как есть.

library-title = Библиотека
library-search = Поиск по библиотеке
library-reading = Чтение библиотеки…
library-failed = Не удалось прочитать библиотеку
library-empty = Пока ничего не отправлено
library-empty-detail = Картинки, файлы, страницы и ссылки, которые вы и ваши агенты отправляете в чатах, сохраняются здесь.
library-no-match = Ничего не найдено
library-no-match-detail = Попробуйте другой запрос или покажите все компьютеры и репозитории.
library-host-failed = { $host } не смог поделиться своей библиотекой. Обновите там Sheprd, если он старый. ({ $error })

# Вкладки.
library-all = Всё
library-media = Медиа
library-mockups = Макеты
library-files = Файлы
library-links = Ссылки

# Фильтры. Последний показывается, когда перечислены элементы только одного чата.
library-all-computers = Все компьютеры
library-all-repositories = Все репозитории
library-anyone = Отправил кто угодно
library-from-agents = Отправлено агентами
library-from-me = Отправлено мной
library-one-chat = Только этот чат

# Как рисуются картинки: с подписями или меньше и по отдельности.
library-captions = Подписи
library-compact = Компактно

# Дни, под которыми перечислены элементы; другие дни показываются как даты.
library-today = Сегодня
library-yesterday = Вчера

library-video = Видео
library-live-page = HTML-страница
library-untitled-picture = Картинка
library-untitled-page = HTML-страница

# Выбранный элемент. «Назад» возвращает к списку в узком окне.
library-back = Назад
library-show-chat = Показать в чате
library-open = Открыть
library-save = Сохранить
library-copy = Скопировать
library-fetching = Загрузка…
library-link-copied = Ссылка скопирована
library-chat-closed = Этот чат закрыт или его компьютер не подключён.
library-purged = Файл был очищен. Его подпись и миниатюра сохранены.
library-sent-by = Отправил
library-you = Вы
library-chat = Чат
library-computer = Компьютер
library-repository = Репозиторий
library-sent = Отправлено
library-shared = Использовалось
library-shared-times = { $count ->
        [one] { $count } раз
        [few] { $count } раза
       *[other] { $count } раз
    }

# В боковой панели чата.
library-open-library = Открыть библиотеку

# Удаление копий старых файлов здесь и на подключённых компьютерах.
library-purge-open = Очистить… ({ $size })
library-purge-title = Очистить старые файлы?
library-purge-detail = Удаляет собственные копии библиотеки на каждом подключённом компьютере. Подписи, миниатюры и ссылки останутся, как и исходные файлы.
library-purge-age = { $days ->
        [365] Старше 1 года
       *[other] Старше { $days } дн.
    }
library-purge-counting = Подсчёт на каждом компьютере…
library-purge-nothing = Ничего настолько старого нет.
library-purge-count = { $count ->
        [one] { $count } файл, { $size }
        [few] { $count } файла, { $size }
       *[other] { $count } файлов, { $size }
    }
library-purge-silent = Не удалось связаться, поэтому без изменений: { $hosts }.
library-purge-cancel = Отмена
library-purge-submit = Очистить файлы
library-purging = Очистка старых файлов…
library-purge-done = { $count ->
        [one] Очищен { $count } файл, { $size }.
        [few] Очищено { $count } файла, { $size }.
       *[other] Очищено { $count } файлов, { $size }.
    }
library-this-computer = этот компьютер

library-viewer-actual = Реальный размер
library-viewer-fit = По размеру окна
