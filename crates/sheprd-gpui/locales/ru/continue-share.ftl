# Лист «Продолжить общую сессию», который открывает страница общей сессии по
# кнопке «Продолжить в Sheprd»: он читает сессию и начинает чат в папке,
# выбранной гостем, с черновиком, указывающим на беседу.

continue-share-title = Продолжить общую сессию
# $agent — агент общей сессии, например Claude; $relay — имя хоста релея;
# $count — сколько сообщений в беседе.
continue-share-subline = { $agent } · поделился через { $relay } · { $count ->
    [one] { $count } сообщение
    [few] { $count } сообщения
   *[other] { $count } сообщений
}
# Пока сессия читается: $relay — имя хоста релея.
continue-share-subline-relay = Поделился через { $relay }
continue-share-loading = Открываю общую сессию…
continue-share-folder = Папка
continue-share-folder-none = Папка не выбрана
continue-share-choose = Выбрать…
# Заголовок системного окна выбора папки.
continue-share-folder-prompt = Выберите папку для чата
continue-share-agent = Агент
continue-share-agents-loading = Поиск агентов на этом компьютере…
continue-share-agents-none = На этом компьютере не установлено ни одного чат-агента. Установите его в Настройки > Чат.
continue-share-preview = Беседа передаётся как контекст
continue-share-preview-empty = В беседе пока нет сообщений.
continue-share-role-user = Пользователь:
continue-share-role-agent = Агент:
continue-share-warning = Эту беседу написал кто-то другой. Новый чат получит её только как контекст: ничего не запустится, пока вы не отправите.
continue-share-cancel = Отмена
continue-share-start = Начать чат
continue-share-starting = Запуск…
continue-share-retry = Повторить
continue-share-save-failed = Не удалось сохранить беседу в собственную папку Sheprd. Проверьте свободное место в домашней папке и попробуйте снова.
# $error объясняет, почему чат не запустился.
continue-share-start-failed = Не удалось начать чат: { $error }
# Неотправленное сообщение, с которым открывается новый чат, чтобы гость
# прочитал и отправил его. $path — файл с общей беседой.
continue-share-draft = Вот беседа, которой со мной поделились: { $path }. Прочитай её и продолжай с того места, где она закончилась.

# Почему сессию не удалось прочитать и что делать дальше.
continue-share-invalid = Эта ссылка на общий доступ недействительна
continue-share-invalid-next = Откройте ссылку заново со страницы общей сессии или попросите новую.
continue-share-gone = Этот общий доступ завершён
continue-share-gone-next = Тот, кто им поделился, прекратил общий доступ. Попросите поделиться снова.
continue-share-expired = Срок действия этой ссылки истёк
continue-share-expired-next = Попросите у того, кто поделился, новую ссылку.
continue-share-offline = Компьютер, с которого идёт общий доступ, недоступен
continue-share-offline-next = Возможно, он спит или оффлайн. Попробуйте через мгновение.
continue-share-version = Для этого общего доступа нужна более новая версия Sheprd
continue-share-version-next = Обновите Sheprd и снова откройте ссылку.
continue-share-helper = Помощник общего доступа Sheprd отсутствует или устарел
continue-share-helper-next = Переустановите или обновите Sheprd и снова откройте ссылку.
continue-share-failed = Не удалось открыть общую сессию
continue-share-failed-next = Попробуйте через мгновение.
# $reason — что, по словам помощника общего доступа, пошло не так.
continue-share-failed-reason = { $reason }
