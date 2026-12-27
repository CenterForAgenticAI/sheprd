settings-voice-lead = Ваш провайдер генерирует ИИ-речь из текста, который вы выберете для озвучивания, и выставляет счёт вашему аккаунту. Сопряжение копирует активный голос и ключ на устройство без голосового аккаунта.
settings-voice-provider = Провайдер речи
settings-voice-id = ID голоса
settings-voice-search-hint = Поиск голосов...
settings-voice-api-key = API-ключ
settings-voice-api-key-optional = API-ключ (необязательно)
settings-voice-code = Код авторизации из OpenRouter
settings-voice-sign-in = Войти через OpenRouter
settings-voice-previewed = Предпросмотр завершён
settings-voice-preview = Прослушать
settings-voice-save = Использовать этот голос
settings-voice-disconnect = Отключить
settings-voice-wispr = Чтобы диктовать с Wispr Flow на Mac или Windows, переведите фокус в поле ввода чата и используйте сочетание клавиш Flow.
settings-voice-choose = Выбрать голос
settings-voice-refresh = Загрузить мои голоса
settings-voice-authorize = Завершить вход
settings-voice-authorized = Подключено. Прослушайте голос, затем выберите «Использовать этот голос».
settings-voice-change = Изменить
settings-voice-close = Закрыть
settings-voice-providers = Выбрать провайдера
settings-voice-in-use = Используется
settings-voice-sign-in-or-key = Вход или API-ключ
settings-voice-stop = Остановить предпросмотр
settings-voice-transcription = Транскрибация
settings-voice-transcription-provider = Провайдер транскрибации
settings-voice-transcription-lead = Голосовой режим отправляет то, что вы говорите, облачному провайдеру, который превращает это в текст сообщения.
# $provider — провайдер голоса для озвучивания, чей ключ также используется для транскрибации.
settings-voice-transcription-derived = Провайдер голоса для озвучивания ({ $provider })
settings-voice-transcription-providers = Выбрать провайдера транскрибации
settings-voice-key-and-address = Адрес, ключ необязателен
settings-voice-transcription-model = Модель
settings-voice-transcription-address = Адрес
settings-voice-transcription-address-hint = Например http://localhost:8000/v1
settings-voice-address = Адрес
settings-voice-address-hint = Например http://localhost:8000/v1
settings-voice-model = Модель
# Сгруппированные разделы диалога Custom (OpenAI-compatible) speech.
settings-voice-section-server = Сервер
settings-voice-section-access = Доступ
settings-voice-section-voice = Голос
# Показывает модели и голоса, которые предлагает ваш собственный сервис.
settings-voice-discover = Найти модели
# Короткий отчёт, который Discover оставляет в уведомлении настроек. Подписи —
# приложения; имена моделей и голосов — аргументы в формулировке сервиса.
settings-voice-discover-no-models = Модели не найдены
# $models — модели, которые умеют говорить.
settings-voice-discover-speech = Речь: { $models }
# $models — модели, которые умеют расшифровывать речь.
settings-voice-discover-transcription = Транскрибация: { $models }
# $count — сколько моделей перечисляет сервис, но ни одна не подходит для речи или транскрибации.
settings-voice-discover-none-capable = { $count ->
        [one] { $count } модель, ни одна не подходит для речи или транскрибации
        [few] { $count } модели, ни одна не подходит для речи или транскрибации
       *[other] { $count } моделей, ни одна не подходит для речи или транскрибации
    }
settings-voice-discover-no-voices = Голоса: сервер их не перечисляет
# $voices — голоса, которые предлагает сервис.
settings-voice-discover-voices = Голоса: { $voices }
# Голос для озвучивания по вашему адресу, например на локальном сервере модели.
settings-voice-custom-note = Любой сервис, совместимый с OpenAI speech API. Укажите базовый адрес и модель; оставьте «Модель» пустой для tts-1. Обычный HTTP работает только для машины в вашей сети, а ключ может быть пустым, если сервер его не требует.
# $provider — имя выбранного провайдера транскрибации.
settings-voice-transcription-footer = То, что вы говорите в голосовом режиме, отправляется в { $provider } как аудио и расходует ваши кредиты. Ключ остаётся на этом компьютере.
settings-voice-transcription-save = Использовать этого провайдера
settings-voice-elevenlabs-not-id = Похоже, это ID ключа. Вставьте сам ключ — он начинается с sk_: ElevenLabs показывает его только один раз при создании.
settings-voice-elevenlabs-permissions = Если вы ограничиваете ключ в ElevenLabs, разрешите Text to Speech и Voices: Read для «Загрузить мои голоса». Для транскрибации через ElevenLabs в голосовом режиме также нужен Speech to Text.
settings-voice-gemini-key = Создайте API-ключ Gemini в Google AI Studio (https://aistudio.google.com/apikey). На бесплатном тарифе Google может использовать отправленные данные для улучшения своих продуктов.
settings-voice-transcription-elevenlabs-permissions = Если вы ограничиваете ключ в ElevenLabs, разрешите Speech to Text.

settings-voice-transcription-language = Язык
settings-voice-transcription-language-hint = Автоопределение (например, fr, en)
settings-voice-transcription-realtime-note = { $models } используют Realtime API от OpenAI, которая передаёт звук в реальном времени; здесь они не работают, так как голосовой режим сначала записывает, а затем расшифровывает.
settings-voice-transcription-discover-none = { $count ->
        [one] { $count } модель, ни одной для расшифровки
        [few] { $count } модели, ни одной для расшифровки
        [many] { $count } моделей, ни одной для расшифровки
       *[other] { $count } моделей, ни одной для расшифровки
    }
settings-voice-transcription-compatible-note = Любой сервис, отвечающий по API расшифровки OpenAI, например локальный сервер Whisper. Простой HTTP работает только для машины в вашей сети, а ключ может быть пустым, если сервер его не требует.
settings-voice-transcription-test = Проверить
settings-voice-transcription-test-stop = Остановить
settings-voice-transcription-test-busy = Расшифровка…
settings-voice-transcription-test-recording = Говорите, затем нажмите «Остановить».
settings-voice-transcription-test-heard = Расшифровано: «{ $text }»
settings-voice-transcription-test-silent = Ничего не услышано. Проверьте микрофон и говорите подольше.
settings-voice-speaking = Речь
settings-voice-speaking-summary = { $provider } · голос { $voice }
settings-voice-speaking-summary-custom = { $provider } · { $model } · голос { $voice }
settings-voice-speaking-empty = Выберите облачный или локальный провайдер, совместимый с OpenAI, чтобы озвучивать ответы.
settings-voice-status-connected = Подключено
settings-voice-status-not-set = Не задано
settings-voice-status-ready = Готово
settings-voice-status-derived = Унаследовано
settings-voice-status-none = Нет
settings-voice-setup = Настроить…
settings-voice-handoff = Передача на телефон
settings-voice-handoff-auto-description = При сопряжении телефона без голосового аккаунта автоматически копируются активный голос и ключ.
settings-voice-handoff-auto = Автоматически
settings-voice-handoff-local-description = Пользовательские серверы речи остаются на этом компьютере и не копируются на сопряжённые телефоны.
settings-voice-handoff-local = Только этот компьютер
settings-voice-transcription-summary-auto = { $provider } · { $model } · автоопределение языка
settings-voice-transcription-summary-lang = { $provider } · { $model } · { $language }
settings-voice-transcription-test-mic = Проверить микрофон
