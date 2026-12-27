# Отправка новой работы на другое устройство: выбор хоста в диалоге нового
# рабочего пространства и уведомления, пока там создаётся checkout.

# Новая облачная машина, которую провайдер создаёт первой; используется внутри
# фраз вроде «Создать в новом контейнере». $noun — ключ, называющий то, как
# провайдер называет свои машины; переводите варианты, а не ключи.
dispatch-new-machine = новую { $noun ->
        [VM] виртуальную машину
        [container] контейнер
        [sandbox] песочницу
        [sprite] спрайт
        [workspace] рабочее пространство
       *[machine] машину
    }
# Плитка для такой машины.
dispatch-new-sandbox = { $noun ->
        [VM] Новая виртуальная машина
        [container] Новый контейнер
        [sandbox] Новая песочница
        [sprite] Новый спрайт
        [workspace] Новое рабочее пространство
       *[machine] Новая машина
    }
dispatch-sandbox-own = Свои файлы и лимиты
dispatch-sandbox-made = Создаётся при создании
dispatch-created-unopened = Создано { $path } на { $host }, но назначение изменилось или не удалось показать. Checkout остаётся на этом хосте.

# Факты на плитке хоста.
dispatch-cores-free =
    { $count ->
        [one] свободно { $count } ядро
       [few] свободно ядра: { $count }
       *[other] свободно ядер: { $count }
    }
dispatch-measuring = измерение...
dispatch-agents-working =
    { $count ->
        [0] агенты не работают
        [one] работает { $count } агент
        [few] работают { $count } агента
       *[other] работают { $count } агентов
    }
# Сведения строки хоста: $free свободных ядер (или ?) и $working работающих агентов.
dispatch-row-detail = свободно { $free } · работает { $working }
# Тихий ярлык хоста: почему он стоит там, где стоит, или чего стоит его выбор.
dispatch-tag-offline = оффлайн
dispatch-tag-best = Лучший вариант
dispatch-tag-current = текущий
dispatch-tag-clone = будет клонирован
dispatch-tag-usual = обычный выбор
# Сначала туда клонируется репозиторий.
dispatch-clone = клонировать
# Поле со списком хостов, не показанных плитками.
dispatch-other = Другие
dispatch-more-hosts =
    { $count ->
        [one] ещё { $count } хост
       [few] ещё хоста: { $count }
       *[other] ещё хостов: { $count }
    }

# Строка состояния задачи. $host — имя устройства или фраза dispatch-new-machine;
# $step — что сейчас делается.
dispatch-making = Создание { $host }: { $step }
dispatch-starting = Запуск на { $host }...
dispatch-step = На { $host }: { $step }...
# Краткие уведомления над терминалом. $error объясняет причину.
dispatch-created = Создано на { $host }
dispatch-not-created = Не создано на { $host }: { $error }
dispatch-setup-gave-up = Скрипт настройки нового рабочего дерева не запустился: его хост не был показан
dispatch-setup-not-started = Скрипт настройки не запустился: { $error }

dispatch-local = Локально
