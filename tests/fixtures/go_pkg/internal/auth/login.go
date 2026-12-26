package auth

type Service struct{}

func Login() {
	signToken()
}

func (s *Service) Run() {
	s.verify()
}
