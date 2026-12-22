Open Media List 0.5
project	urn:uuid:d1643242-7d7d-42e3-b7d2-afd27090e275
name	cut.otio
description	Recovery list for a saved edit
license	Rights unspecified. Obtain permission from the rights holder.
recovery	Check all selected bytes. Map shelf to the authorised complete media directory.
revision	urn:uuid:c1882901-7ef3-4bd6-ba95-e40dfed5e62a
published	2026-12-17T00:59:20Z
parent	urn:uuid:aef1df06-dd28-4e0e-9c4b-33dda2057964
end
asset	urn:uuid:dfcb5852-7250-4a0d-b33a-976e8e3aaeea
name	B/C0001.MP4
end
file	urn:uuid:3e5e10f0-b2a7-42dc-abdf-9a35d190142b
asset	urn:uuid:dfcb5852-7250-4a0d-b33a-976e8e3aaeea
name	B/C0001.MP4
path	data/B/C0001.MP4
mime	video/mp4
size	12775
sha256	88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c
role	original
requires	urn:uuid:61efaa43-f2ad-4f20-b470-188ec145d45f
end
file	urn:uuid:61efaa43-f2ad-4f20-b470-188ec145d45f
asset	urn:uuid:dfcb5852-7250-4a0d-b33a-976e8e3aaeea
name	B/C0001.XML
path	data/B/C0001.XML
mime	application/xml
size	38
sha256	2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7
role	sidecar
end
asset	urn:uuid:f6b285ce-798e-4880-87ea-becfeee668df
name	sound/tone.wav
end
file	urn:uuid:896f5249-da46-4116-bf2d-5e16dc49ca7e
asset	urn:uuid:f6b285ce-798e-4880-87ea-becfeee668df
name	sound/tone.wav
path	data/sound/tone.wav
mime	audio/wav
size	96078
sha256	29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc
role	original
end
asset	urn:uuid:c39e4830-099a-42be-912b-e6800e001fe4
name	cut.otio
end
file	urn:uuid:2553650c-d821-4250-ad1a-5e1a5d273390
asset	urn:uuid:c39e4830-099a-42be-912b-e6800e001fe4
name	cut.otio
path	data/cut.otio
mime	application/json
size	5374
sha256	959b6ba8f20d26202a188a9dc0af4963f349c602d300b66e805f9aaea842d4f8
role	edit
method	OTIO JSON external references plus required same-stem uppercase XML for video
coverage	complete
discovery	scan
requires	urn:uuid:3e5e10f0-b2a7-42dc-abdf-9a35d190142b
requires	urn:uuid:896f5249-da46-4116-bf2d-5e16dc49ca7e
end
copy	urn:uuid:53516fed-bc86-4101-bdbe-7f590b60ecfe
file	urn:uuid:3e5e10f0-b2a7-42dc-abdf-9a35d190142b
store	shelf
key	B/C0001.MP4
end
copy	urn:uuid:c4fe2401-18cc-46e1-90e7-eafac5285f30
file	urn:uuid:61efaa43-f2ad-4f20-b470-188ec145d45f
store	shelf
key	B/C0001.XML
end
copy	urn:uuid:7f459c5a-68e5-4285-9245-081b695558e7
file	urn:uuid:896f5249-da46-4116-bf2d-5e16dc49ca7e
store	shelf
key	sound/tone.wav
end
copy	urn:uuid:5de9c90a-ee08-4265-9bc7-135e6468c210
file	urn:uuid:2553650c-d821-4250-ad1a-5e1a5d273390
store	package
key	data/cut.otio
end
event	urn:uuid:1d907a9d-a89c-4b45-9883-f3556e02860e
copy	urn:uuid:53516fed-bc86-4101-bdbe-7f590b60ecfe
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:032d1fe2-1fcc-4b37-8ff0-575cf965b0e1
copy	urn:uuid:c4fe2401-18cc-46e1-90e7-eafac5285f30
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:007a96fe-9b3a-4d88-aed2-8400be4847cb
copy	urn:uuid:5de9c90a-ee08-4265-9bc7-135e6468c210
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:91d4b0e3-42f4-482e-b0d4-deb120ce92b9
copy	urn:uuid:7f459c5a-68e5-4285-9245-081b695558e7
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
seal	50d3da0d0e0dce0720d6a8d93a7515ab47f3c551a5766fa76449d39edaa33653
