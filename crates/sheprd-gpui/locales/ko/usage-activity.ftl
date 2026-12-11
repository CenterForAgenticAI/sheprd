usage-activity-all-machines = 모든 기기
usage-activity-updating = 업데이트하는 중…
usage-activity-loading = 토큰 사용량을 읽는 중…
usage-activity-error = 토큰 사용량을 읽지 못했습니다: { $error }
usage-activity-empty = 이 기간에는 아직 토큰 사용량이 없습니다. Sheprd는 이 컴퓨터와 연결된 기기의 Claude Code, Codex, Pi, omp 세션 파일에서 사용량을 읽습니다.
usage-activity-cost = 예상 비용
usage-activity-processed = 처리한 토큰
usage-activity-across = 세션 { $sessions }개 · 기기 { $machines }대
usage-activity-change = { $direction ->
        [up] ▲
       *[down] ▼
    } 이전 { $range } 대비 { $percent }%
usage-activity-no-previous = 이전 { $range }에는 없음
usage-activity-chart = { $bucket ->
        [hour] { $metric ->
            [cost] 시간별 비용
           *[tokens] 시간별 처리 토큰
        }
       *[day] { $metric ->
            [cost] 일별 비용
           *[tokens] 일별 처리 토큰
        }
    }
usage-activity-providers = 제공자
usage-activity-share = { $metric ->
        [cost] 비용
       *[tokens] 토큰
    }의 { $percent } · { $other }
usage-activity-share-tokens = { $tokens } 토큰
usage-activity-unpriced-value = 가격 없음
usage-activity-totals = 합계
usage-activity-per-active = 활동한 { $bucket ->
        [hour] 시간
       *[day] 날
    }당 { $tokens }
usage-activity-savings = 캐시 절감
usage-activity-savings-times = 예상 비용의 { $times }배
usage-activity-cached = 캐시된 입력
usage-activity-cached-share = 입력의 { $percent }
usage-activity-uncached = 캐시되지 않은 입력
usage-activity-written = 캐시에 { $tokens } 기록
usage-activity-output = 출력
usage-activity-reasoning = 추론 { $tokens } 포함
usage-activity-unpriced = 가격 없음
usage-activity-unpriced-note = (토큰 기준, 가격을 모르는 모델)
usage-activity-cost-section = 비용
usage-activity-by-type = 유형별
usage-activity-type-input = 입력
usage-activity-type-cache-read = 캐시 읽기
usage-activity-type-cache-write = 캐시 쓰기
usage-activity-type-output = 출력
usage-activity-by-speed = 속도별
usage-activity-speed-standard = 표준
usage-activity-speed-fast = 빠름
usage-activity-fast-premium = 빠른 모드 추가 요금 { $cost }
usage-activity-models = 모델별
usage-activity-machines = 기기별
usage-activity-projects = 프로젝트별
usage-activity-sessions = 가장 많이 쓴 세션
usage-activity-untitled = 제목 없는 세션
usage-activity-no-project = 폴더 없음
usage-activity-note = 비용은 각 응답의 모델과 토큰 유형에 API 가격을 적용해 추정합니다. 요금제는 이렇게 청구하지 않습니다.
