# Сервисы ревью (Greptile, self-hosted reviewer или любой совместимый сервер):
# плотная лента замечаний по серьёзности в правой панели ACP-чата.

reviews-rail-issues = Замечания ревью
reviews-rail-open-count = Открытых: { $count }
reviews-rail-confidence = Уверенность { $score }/5
reviews-rail-confidence-from = { $service } { $score }/5
reviews-rail-incomplete = Замечания недоступны
reviews-rail-sign-in-again = Войдите снова
reviews-rail-pr = PR #{ $number }
reviews-rail-trigger = Запустить ревью
reviews-rail-triggering = Постановка в очередь…
reviews-rail-refresh = Обновить
reviews-rail-more = ещё +{ $count }
reviews-rail-sources = Источники: { $services }
reviews-rail-resolved = Решено: { $count }
reviews-trigger-queuing = Постановка ревью в очередь для PR #{ $number }…
reviews-trigger-queued = Ревью { $service } поставлено в очередь для PR #{ $number }.
reviews-trigger-no-pr = Для этого чата не найден pull request в GitHub или GitLab.
reviews-trigger-no-service = Ни один сервис ревью с выполненным входом не может поставить ревью в очередь. Настройте его в «Настройки > Провайдеры > Сервисы ревью».
reviews-trigger-failed = Не удалось поставить ревью { $service } в очередь: { $error }

reviews-rail-compact = Ревью
reviews-rail-loading = Загрузка…
reviews-rail-fix-all = Исправить всё
