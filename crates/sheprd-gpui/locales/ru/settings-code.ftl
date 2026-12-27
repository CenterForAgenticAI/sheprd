# Settings > Code: where VS Code tabs' server comes from, its license, the
# check of a server's address, and px0's workbench address.

settings-code-vscode = VS Code
settings-code-start = Запускать VS Code автоматически
settings-code-address = Использовать адрес
settings-code-no-pages = Эта сборка не показывает страниц, поэтому не запускает VS Code.
settings-code-finding = Поиск VS Code…
settings-code-found = VS Code: { $path }
settings-code-missing = VS Code не найден в PATH или в Applications. Установите его, чтобы приложение запускало его, или используйте адрес сервера, который вы запускаете.

settings-code-server = Сервер
settings-code-start-note = Приложение запускает `code serve-web` на 127.0.0.1, когда вкладке VS Code он впервые нужен, и останавливает при выходе.
settings-code-idle = Ещё не запущено.
settings-code-starting = Запуск VS Code… (первый запуск скачивает его)
settings-code-running = Работает на { $address }
settings-code-failed = { $error } Повтор…
settings-code-license-terms = Сервер VS Code — программное обеспечение Microsoft. Запуск означает принятие условий лицензии Visual Studio Code Server и заявления о конфиденциальности Microsoft, поэтому приложение запускает его только после принятия.
settings-code-license-link = Условия лицензии
settings-code-privacy-link = Заявление о конфиденциальности
settings-code-accept = Принять и запустить

settings-code-address-note = Запустите сервер командой `code serve-web`, затем вставьте адрес, который он выведет, вместе с токеном ?tkn=.
settings-code-address-invalid = Введите http- или https-адрес, например { $example }
settings-code-test = Проверить соединение
settings-code-testing = Проверка…
settings-code-connected = Подключено к VS Code
settings-code-commit = коммит { $commit }

settings-code-px0 = px0
settings-code-px0-placeholder = Автоматически или { $example }
settings-code-px0-note = Оставьте адрес пустым, чтобы найти локальную workbench или запустить установленный px0 при открытии вкладки. Укажите адрес, чтобы подключиться к workbench, которую вы запускаете сами.
settings-code-px0-invalid = Используйте loopback HTTP-адрес workbench без учётных данных, запроса или фрагмента.
settings-code-px0-apply = Применить адрес px0
# Under the address field when [code] token_file is set; $path is that file.
# Neutral: the file may be missing, and the config warning card says so.
settings-code-token-file = Файл токена: { $path }

