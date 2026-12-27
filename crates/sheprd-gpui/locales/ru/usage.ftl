# Использование плана: сегменты строки состояния, панель, которую открывает сегмент,
# и раздел Usage на панели активности. Имена сервисов, аккаунтов, планов и хостов
# показываются как сообщает источник.

usage-section-title = Использование
# Страницы раздела: расходы и использование агентов, лимиты плана,
# а также CPU и память машин.
usage-section-cost = Расходы
usage-section-tokens = Токены
usage-section-limits = Лимиты
usage-section-machines = Машины
# Ваше собственное использование Sheprd: запросы, часы, серии, клики.
usage-section-you = Вы
usage-refresh = Обновить
usage-updating = Обновление…
usage-off = Учёт использования плана выключен. Включите Usage в Настройках, чтобы видеть лимиты ваших агентов.
usage-not-read-yet = Ещё не читалось
usage-read-while-selected = Читается, пока выбран этот хост
usage-no-agents = На этом хосте не найдено агентов с выполненным входом.
usage-not-updated-yet = Ещё не обновлялось
# $time — обратный отсчёт, например «2h 53m».
usage-updated-ago = Обновлено { $time } назад
usage-updated-just-now = Обновлено меньше минуты назад
# Строка панели под именем сервиса: $updated — одно из сообщений usage-updated выше,
# $host — хост, откуда получены числа.
usage-panel-subtitle = { $updated } · { $host }

# Строка состояния.
usage-unavailable = Использование недоступно
usage-refresh-usage = Обновить использование
# Что произносит экранный диктор для сегмента сервиса.
usage-segment = Использование { $name }: использовано { $percent }%
usage-segment-idle = Использование { $name }
# Окно сегмента: использовано $percent и $time до сброса.
usage-bar-resets = использовано { $percent }% { $time }
# Окно, которое сервис называет сам, например квота модели.
usage-bar-named = использовано { $percent }% { $name }
# Окно с неизвестным временем сброса, по длине, сокращённо.
usage-bar-kind = использовано { $percent }% { $kind ->
        [session] 5 ч
        [daily] день
        [weekly] нед
       *[monthly] мес
    }

# Обратный отсчёт, сокращённо: 47m, 2h 53m, 4d 11h.
usage-countdown-minutes = { $minutes }м
usage-countdown-hours = { $hours } ч { $minutes } м
usage-countdown-days = { $days } д { $hours } ч

# Название лимита; $name — окно, которое сервис называет сам.
usage-kind = { $kind ->
        [session] Сессия
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
       *[named] { $name }
    }
usage-limit-left = { $kind ->
        [session] Сессия
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
       *[named] { $name }
    } осталось { $left }%
usage-left = Осталось { $left }%
usage-resets-in = Сброс через { $time }
usage-pace-ran-out = Закончилось
# Идёт ли расход быстрее равномерного темпа ($margin процентов), и хватит ли
# оставшегося до сброса окна или оно закончится через $time.
usage-pace = { $standing ->
        [reserve] Запас { $margin }%
        [deficit] Дефицит { $margin }%
       *[even] В темпе
    } · { $outlook ->
        [runs-out] Закончится через { $time }
       *[lasts] Хватит до сброса
    }
# $amount и $total — суммы со своей единицей, например $12.30.
usage-balance-of = { $amount } из { $total }

# Баланс в кредитах сервиса. $amount — число как написано, например 1,250;
# $count — то же число для выбора формы.
usage-amount-credits = { $count ->
        [one] { $amount } кредит
       [few] { $amount } кредита
       *[other] { $amount } кредитов
    }
# Баланс в поинтах сервиса; как usage-amount-credits.
usage-amount-points = { $count ->
        [one] { $amount } поинт
       [few] { $amount } поинта
       *[other] { $amount } поинтов
    }
# Баланс в code review; как usage-amount-credits.
usage-amount-reviews = { $count ->
        [one] { $amount } ревью
       *[other] { $amount } ревью
    }
# Баланс в единице, которую использует только один сервис, с именем как у него ($unit),
# например DIEM.
usage-amount-named = { $amount } { $unit }

# Панель.
usage-dashboard = Панель использования
usage-status-page = Страница состояния
usage-daily-spend = Расход за день
usage-other-accounts = Другие аккаунты
usage-account-disabled = отключён
# Почему числа другого аккаунта claude-swap отсутствуют или устарели, и
# исключает ли claude-swap его из ротации ($disabled — yes или no).
usage-account-note = { $status ->
        [stale] последние известные
        [token-expired] токен истёк
        [api-key] API-ключ
        [keychain] связка ключей недоступна
        [relogin] нужен повторный вход
        [foreign] чужие учётные данные
        [no-credentials] нет учётных данных
       *[unavailable] недоступно
    }{ $disabled ->
        [yes] , отключён
       *[no] {""}
    }
usage-keychain-needed = Данные входа { $name } хранятся в связке ключей macOS, поэтому при чтении macOS запросит разрешение. Выберите «Всегда разрешать», чтобы видеть эти числа при запуске без повторных запросов.
usage-keychain-allow = Разрешить доступ к связке ключей
usage-keychain-denied = macOS не разрешила доступ к данным входа { $name }. Попробуйте снова, чтобы macOS спросила ещё раз.
usage-keychain-try-again = Попробовать снова
usage-setup = Настроить
# $setting — ключ конфигурации, например [usage.providers.zai] api_key, а
# $variables — переменные окружения, которые тоже его задают.
usage-setup-setting-or-env = { $setting } или { $variables }
