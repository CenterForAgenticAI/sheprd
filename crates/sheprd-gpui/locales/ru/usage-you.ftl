# Страница «Вы» раздела «Использование»: личное использование Sheprd,
# собранное из истории сессий агентов (промпты, оценочные часы, серии) и из
# того, что приложение посчитало само (клики, клавиши, путь указателя, команды).

usage-you-range-year = 365 д
usage-you-updating = Обновление…
usage-you-loading = Читаю вашу историю…
usage-you-error = Не удалось прочитать вашу историю: { $error }
usage-you-empty = За этот период промптов ещё не было. Sheprd считает промпты, которые вы отправляете Claude Code, Codex, Pi и omp, по их файлам сессий на этом компьютере и на машинах, к которым он подключается.
# Часы агентов на один ваш час: $value выглядит как 2.4.
usage-you-leverage = Рычаг
usage-you-leverage-value = { $value }×
usage-you-leverage-note = Часы агентов на один ваш час
usage-you-leverage-none = Пока недостаточно данных
usage-you-active = Ваши часы
usage-you-active-note = Оценка по времени отправки промптов
usage-you-agents = Часы агентов
usage-you-agents-note = Суммарно по агентам, работавшим одновременно
usage-you-prompts = Отправлено промптов
usage-you-prompts-note = { $sessions ->
        [1] В одной сессии
        [one] В { $sessions } сессии
       *[other] В { $sessions } сессиях
    }
usage-you-worktrees = Новые рабочие деревья
usage-you-worktrees-note = Впервые использованы за этот период
usage-you-streak = Серия
usage-you-streak-value = { $days ->
        [1] Один день
       *[other] { $days } дн.
    }
usage-you-streak-note = Самая длинная { $longest } · активных дней { $active }
# Изменение относительно предыдущего периода. $direction — up или down; $percent — целое число; $range — 7d, 30d, 90d или 365d.
usage-you-change = { $direction ->
        [up] ▲
       *[down] ▼
    } { $percent }% к предыдущему периоду { $range }
# Длительности: $hours и $minutes — целые числа.
usage-you-hours = { $hours } ч
usage-you-minutes = { $minutes } мин
usage-you-chart = Часы по дням
usage-you-chart-you = Вы
usage-you-chart-agents = Агенты
# День под курсором: $day — дата, $you и $agents — длительности, $prompts — количество.
usage-you-chart-day = { $day } · вы { $you } · агенты { $agents } · { $prompts ->
        [1] один промпт
       *[other] промптов: { $prompts }
    }
usage-you-hours-of-day = Когда вы отправляете промпты
usage-you-night = { $percent }% между 22:00 и 05:00
usage-you-every-day = Каждый день
usage-you-prompting = Ваши промпты
usage-you-median-words = Слов на промпт
usage-you-words = Написано слов
usage-you-phone = С телефона
usage-you-images = С изображением
usage-you-hands = В приложении
usage-you-clicks = Клики
usage-you-keys = Нажатия клавиш
usage-you-pointer = Путь указателя
usage-you-shortcuts = Через сочетания клавиш
# Путь указателя: $meters — целое число, $km — с одним знаком после запятой.
usage-you-meters = { $meters } м
usage-you-km = { $km } км
usage-you-hands-since = Считается внутри Sheprd с { $day }; какие именно клавиши — никогда
usage-you-hands-none = Sheprd начнёт считать клики и клавиши сейчас; только количество, никогда — какие именно клавиши.
usage-you-devices = Откуда вы отправляли промпты
usage-you-device-desktop = Sheprd на компьютере
usage-you-device-phone = Sheprd на телефоне
usage-you-device-terminal = Терминал Sheprd
usage-you-device-other = Прямо в агенте
usage-you-agents-share = Агенты
usage-you-models = Модели
usage-you-projects = Проекты по часам агентов
usage-you-commands = Команды, которые вы запускаете чаще всего
usage-you-commands-none = Пока ничего не посчитано
usage-you-count = { $count }
usage-you-note = Часы — это оценка: каждый промпт учитывает время с момента предыдущего, но не больше 10 минут; у агентов считаются паузы между шагами, тоже не больше 10 минут каждая. История доступна с { $day }.
usage-you-note-empty = Часы — это оценка: каждый промпт учитывает время с момента предыдущего, но не больше 10 минут; у агентов считаются паузы между шагами, тоже не больше 10 минут каждая.
# Поделиться в X: карточка копируется и сохраняется, затем открывается X с готовым текстом.
usage-you-share = Поделиться в X
usage-you-sharing = Готовлю карточку…
# Показывается на кнопке, пока сводка «Вы», которой делятся, ещё читается.
usage-you-share-loading = Поделиться в X…
usage-you-design-title = Выберите карточку для публикации
usage-you-design-classic = Классика
usage-you-design-classic-note = Рычаг, плитки, столбик на каждый день
usage-you-design-receipt = Чек
usage-you-design-receipt-note = Кассовый чек за ваш период
usage-you-design-story = История
usage-you-design-story-note = Портретный формат для сторис
usage-you-design-grid = Сетка
usage-you-design-grid-note = Квадрат на каждый день
# Оценочные часы пользователя в день, в среднем с начала истории.
usage-you-daily = День с Sheprd
# $days — сколько дней охватывает среднее.
usage-you-daily-note = В среднем за { $days } дн. с момента начала
usage-you-share-done-title = Карточка скопирована
# $path — куда сохранена карточка.
usage-you-share-done = Вставьте её в свой пост в X. Она также сохранена как { $path }.
usage-you-share-failed-title = Не удалось сделать карточку
# $error объясняет, почему карточку не удалось отрисовать.
usage-you-share-draw-failed = Не удалось отрисовать карточку: { $error }
# $path — куда нужно было сохранить карточку; $error — причина от системы.
usage-you-share-save-failed = Не удалось сохранить { $path }: { $error }
usage-you-share-no-folder = Нет папки, куда можно сохранить карточку.
