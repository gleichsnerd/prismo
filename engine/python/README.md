# prismo-engine (Python)

Python bindings for [Prismo Engine](../README.md), a deep polyphonic synthesizer in C.

```sh
make python            # in the prismo-engine folder: builds libprismo_engine, copies it and the factory content here
pip install ./python
```

```python
from prismo_engine import Synth

synth = Synth(48000)
synth.load_patch("Glass pad")
synth.save_wav("pad.wav", synth.play([57, 60, 64], seconds=2, release=2))
```

The wheel carries the libprismo_engine built on your machine, so build it where you'll use it.
See the main README for the full API.
