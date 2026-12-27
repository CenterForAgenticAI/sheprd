# Диалог контрольных точек строки рабочего пространства: снимки checkout и
# восстановление одного из них.

checkpoints-title = История рабочего дерева
# Рабочее пространство и ветка checkout под заголовком.
checkpoints-subtitle = { $workspace } · { $branch }
# $label — имя контрольной точки; $age говорит, когда она была сделана,
# например "3 min ago", пока по-английски.
checkpoints-restore-title = Восстановить «{ $label }» на момент { $age }?
checkpoints-restore-note = Файлы в этом checkout вернутся к тогдашнему состоянию, а { $branch } перейдёт на коммит, который был тогда. Файлы, созданные позже, будут удалены; игнорируемые файлы не затрагиваются.
checkpoints-undo-note = Текущее состояние сначала сохраняется как контрольная точка, так что это можно отменить.
checkpoints-agent-working = Агент в этом рабочем пространстве ещё работает и может продолжать менять файлы.
checkpoints-loading = Загрузка контрольных точек...
checkpoints-empty = Контрольных точек пока нет. Она создаётся каждый раз, когда агент здесь начинает или заканчивает ход.
checkpoints-off = Контрольных точек нет. Параметр «Контрольные точки ходов агента» выключен в Настройки > Общие.
checkpoints-cancel = Отмена
checkpoints-close = Закрыть
checkpoints-restore = Восстановить
checkpoints-restoring = Восстановление...
# Сколько файлов изменила контрольная точка, кратко рядом с +additions и
# −deletions.
checkpoints-files = { $count }ф
# Заголовок дня над вчерашними контрольными точками; $date — месяц и день.
checkpoints-yesterday = Вчера, { $date }

checkpoints-jump = Перейти к ходу
checkpoints-before = Восстановить до хода…
checkpoints-changes = { $count ->
        [one] { $count } файл
        [few] { $count } файла
        [many] { $count } файлов
       *[other] { $count } файлов
    }
checkpoints-diff = Показать diff
checkpoints-hide = Скрыть diff
checkpoints-reading = Чтение изменений…
checkpoints-truncated = Показана первая часть diff.
checkpoints-unavailable = Не удалось загрузить этот diff. Проверьте «Историю рабочего дерева».
checkpoints-scope = Это затронет всё рабочее дерево, включая изменения других агентов. Ваш чат останется как есть.
checkpoints-restore-before = Восстановить рабочее дерево до «{ $prompt }»?
