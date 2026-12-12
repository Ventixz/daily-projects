PYTHON ?= python3
VENV    = .venv

# Standard library only: no install step.
test:
	$(PYTHON) -m unittest discover -s tests -v

demo:
	$(PYTHON) -m unsup iris
	$(PYTHON) -m unsup moons
	$(PYTHON) -m unsup choose-k

# Answer key: rerun everything with scikit-learn and SciPy present, so the
# tests in tests/test_against_sklearn.py run instead of being skipped.
crosscheck: $(VENV)/.ok
	$(VENV)/bin/python -m unittest discover -s tests -v

$(VENV)/.ok:
	$(PYTHON) -m venv $(VENV)
	$(VENV)/bin/pip install -q scikit-learn scipy
	touch $@

clean:
	rm -rf $(VENV) unsup/__pycache__ tests/__pycache__

.PHONY: test demo crosscheck clean
