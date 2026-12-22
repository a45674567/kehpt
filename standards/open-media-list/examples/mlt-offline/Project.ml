Open Media List 0.5
project	urn:uuid:ed45cbfe-016a-4caf-bfef-8a236c4092fa
name	cut.mlt
description	Recovery list for a saved edit
license	Rights unspecified. Obtain permission from the rights holder.
recovery	Check all selected bytes. Map shelf to the authorised complete media directory.
revision	urn:uuid:9eb8f297-7924-44db-9737-654f952b692f
published	2026-12-17T00:59:20Z
parent	urn:uuid:f39b0671-2c34-4890-a908-b2b799360418
end
asset	urn:uuid:5071ac00-86d6-4488-9473-3d32de8795dd
name	B/C0001.MP4
end
file	urn:uuid:4385cc69-cc0e-494c-bdf1-687d287dbde2
asset	urn:uuid:5071ac00-86d6-4488-9473-3d32de8795dd
name	B/C0001.MP4
path	data/B/C0001.MP4
mime	video/mp4
size	12775
sha256	88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c
role	original
requires	urn:uuid:a34da4a9-20b8-4b31-99a9-fa8a3407ab81
end
file	urn:uuid:a34da4a9-20b8-4b31-99a9-fa8a3407ab81
asset	urn:uuid:5071ac00-86d6-4488-9473-3d32de8795dd
name	B/C0001.XML
path	data/B/C0001.XML
mime	application/xml
size	38
sha256	2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7
role	sidecar
end
asset	urn:uuid:bccb2b9c-efe8-4e95-9484-8e17aa105a51
name	sound/tone.wav
end
file	urn:uuid:4b058b5e-f92c-499d-adf0-a2269f6ef712
asset	urn:uuid:bccb2b9c-efe8-4e95-9484-8e17aa105a51
name	sound/tone.wav
path	data/sound/tone.wav
mime	audio/wav
size	96078
sha256	29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc
role	original
end
asset	urn:uuid:8f407630-17f1-4223-b56b-ee4d94fac35e
name	cut.mlt
end
file	urn:uuid:af5a3cb1-d770-4ae0-b06f-37ce9c39d39f
asset	urn:uuid:8f407630-17f1-4223-b56b-ee4d94fac35e
name	cut.mlt
path	data/cut.mlt
mime	application/xml
size	852
sha256	32c4041adf29e3d118066c7bab0716b0f5dd4762e483ceaba030dca48c6e71f0
role	edit
method	MLT XML avformat producers plus required same-stem uppercase XML for video
coverage	complete
discovery	scan
requires	urn:uuid:4385cc69-cc0e-494c-bdf1-687d287dbde2
requires	urn:uuid:4b058b5e-f92c-499d-adf0-a2269f6ef712
end
copy	urn:uuid:fdd7ec09-5ffc-4d62-af86-5ac547d13cf3
file	urn:uuid:4385cc69-cc0e-494c-bdf1-687d287dbde2
store	shelf
key	B/C0001.MP4
end
copy	urn:uuid:bd8575ed-e8d4-4625-99e9-656af4b45c09
file	urn:uuid:a34da4a9-20b8-4b31-99a9-fa8a3407ab81
store	shelf
key	B/C0001.XML
end
copy	urn:uuid:094dc786-7c19-4a2f-8ba9-d4b770c8972f
file	urn:uuid:4b058b5e-f92c-499d-adf0-a2269f6ef712
store	shelf
key	sound/tone.wav
end
copy	urn:uuid:dfe178dd-2916-49c0-ad4a-17cd70c3da4c
file	urn:uuid:af5a3cb1-d770-4ae0-b06f-37ce9c39d39f
store	package
key	data/cut.mlt
end
event	urn:uuid:342c183f-0fb5-4783-be6e-0960cdb48e0c
copy	urn:uuid:fdd7ec09-5ffc-4d62-af86-5ac547d13cf3
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:037b9ce2-a548-4d84-8618-e458114e46be
copy	urn:uuid:bd8575ed-e8d4-4625-99e9-656af4b45c09
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:e39b6bbf-7434-40be-a710-3e240114b77f
copy	urn:uuid:dfe178dd-2916-49c0-ad4a-17cd70c3da4c
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
event	urn:uuid:ad7df69b-e9c4-4ed2-af83-c49c03b2c537
copy	urn:uuid:094dc786-7c19-4a2f-8ba9-d4b770c8972f
at	2026-12-17T00:59:20Z
outcome	verified
agent	Open Media List scanner 0.3
end
seal	cafe2777a4bf4f4782c3444d9dc4aace6ff4dcc962e6066c142c6605bc216095
