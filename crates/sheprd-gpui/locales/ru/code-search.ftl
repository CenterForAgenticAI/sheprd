# «Перейти к символу» и «Перейти к файлу»: список по checkout панели в фокусе.

code-search-title-symbols = Перейти к символу
code-search-title-files = Перейти к файлу
code-search-placeholder-symbols = Перейти к функции, типу или модулю...
code-search-placeholder-files = Перейти к файлу или file:line...
# Вкладки, которые переключают между ними.
code-search-symbols = Символы
code-search-files = Файлы
code-search-reading = Чтение checkout...
# Сколько результатов показано из скольких есть. $more равно "yes", когда
# результатов больше, чем перечисляет список; $partial равно "yes", когда
# checkout был слишком большим, чтобы прочитать его целиком.
code-search-count =
    { $partial ->
        [yes]
            { $more ->
                [yes] { $shown }+ из { $total } (checkout слишком большой, часть пропущена)
               *[no] { $shown } из { $total } (checkout слишком большой, часть пропущена)
            }
       *[no]
            { $more ->
                [yes] { $shown }+ из { $total }
               *[no] { $shown } из { $total }
            }
    }
code-search-no-symbols = Нет подходящих символов.
code-search-no-files = Нет подходящих файлов.
# Клавиши, которые принимает список. $viewer — клавиша, открывающая просмотр,
# ⌘Enter или Ctrl-Enter.
code-search-hints = ↑ / ↓ навигация · Tab символы/файлы · Enter редактор · { $viewer } просмотр · Esc отмена
# Место символа, path:line, когда в его файле есть незакоммиченные изменения.
code-search-symbol-changed = { $place }  · изменено
# Какое определение представляет символ.
code-search-kind-function = function
code-search-kind-method = method
code-search-kind-type = type
code-search-kind-module = module
code-search-kind-constant = constant
code-search-kind-implementation = impl
code-search-kind-macro = macro
# Значок изменённого файла: файл, который Git ещё не отслеживает, или файл
# без подсчёта строк.
code-search-badge-new = новый
code-search-badge-binary = двоичный

# Строка под путём изменённого файла. Новый файл — тот, который Git ещё не
# отслеживает. $ago — сколько времени прошло с последней записи, например 5 min ago
# или yesterday.
code-search-new-ago = Новый { $ago }
code-search-changed-ago = Изменён { $ago }
code-search-new = Новый
code-search-changed = Изменён
