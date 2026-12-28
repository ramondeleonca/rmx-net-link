# One open WebSocket protocol, with the state on the Station

Tempo, beat and every control travel as documented JSON over WebSocket, and our own Panel gets no private channel. The Station owns the state, so several Panels stay in sync and the last touch wins. This leaves room for other programs and for MIDI, at the cost of keeping the protocol stable.
